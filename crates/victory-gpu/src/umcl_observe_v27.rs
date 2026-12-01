//! V27 stage 3a: observe actual section mapping lifetimes in the canonical
//! ledger. Never influence production allocation, residency, or GPU access.
//! Call only under the existing VIEWS write lock; no callback takes VIEWS.
use crate::umcl_v27::{Ledger, Side, PAGE};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Mutex, OnceLock};
const MAX_PAGES: usize = 524_288;
struct Observer {
    ledger: Ledger,
    keys: BTreeMap<(u64,u64), BTreeSet<u64>>,
    ranges: BTreeMap<u64, (u64,u64,u64)>,
    identities: BTreeMap<u64,(u64,u64)>,
    checked: u64,
    uncovered: u64,
    mapped: u64,
    removed: u64,
    skipped: u64,
    failed: bool,
}
impl Observer {
    fn new() -> Self {
        Self { ledger: Ledger::new(MAX_PAGES as u64*PAGE,0),
            keys:BTreeMap::new(), ranges:BTreeMap::new(), identities:BTreeMap::new(),
            checked:0,uncovered:0,
            mapped:0,removed:0,skipped:0,failed:false }
    }
    fn map(&mut self, base:u64, bytes:u64, generation:u64, offset:u64) -> Result<(), &'static str> {
        // Unaligned/partial views cannot be modelled as complete 64 KiB pages.
        // Do not claim coverage for those events, or physical committed bytes.
        if bytes==0 || base%PAGE!=0 || bytes%PAGE!=0 || offset%PAGE!=0
            || base.checked_add(bytes).is_none() || offset.checked_add(bytes).is_none() {
            self.skipped+=1;return Ok(());
        }
        if self.ranges.contains_key(&base) {return Err("duplicate view");}
        if bytes/PAGE > MAX_PAGES as u64 || self.ledger.snapshot().mapped_pages as u64+bytes/PAGE > MAX_PAGES as u64 {
            self.skipped+=1;return Ok(());
        }
        for delta in (0..bytes).step_by(PAGE as usize) {
            let va=base+delta;let key=(generation,offset+delta);
            let original=self.keys.get(&key).and_then(|set|set.first().copied());
            if let Some(original)=original {
                self.ledger.alias(original,va).map_err(|_|"alias conflict")?;
            } else {
                self.ledger.map_range(va,PAGE,Side::Host).map_err(|_|"page conflict")?;
            }
            let id=self.ledger.physical_identity(va).map_err(|_|"missing ledger identity")?;
            match self.identities.get(&id) {
                Some(old) if *old!=key => return Err("physical identity collision"),
                Some(_) => {},
                None => {self.identities.insert(id,key);}
            }
            self.keys.entry(key).or_default().insert(va);
        }
        self.ranges.insert(base,(bytes,generation,offset));
        self.mapped+=1;Ok(())
    }
    fn remove(&mut self,base:u64)->Result<(), &'static str>{
        let Some((bytes,generation,offset))=self.ranges.remove(&base) else{return Ok(());};
        for delta in (0..bytes).step_by(PAGE as usize){
            let va=base+delta;let key=(generation,offset+delta);
            let id=self.ledger.physical_identity(va).map_err(|_|"missing unmap identity")?;
            self.ledger.unmap(va).map_err(|_|"unmap conflict")?;
            let set=self.keys.get_mut(&key).ok_or("missing key")?;
            if !set.remove(&va){return Err("missing alias");}
            if set.is_empty(){
                self.keys.remove(&key);
                if self.identities.remove(&id)!=Some(key){return Err("identity retirement mismatch");}
            }
        }
        self.removed+=1;Ok(())
    }
    fn resolve(&self, address:u64)->Result<Option<(u64,u64)>, &'static str>{
        if address%PAGE!=0 {return Ok(None);}
        match self.ledger.physical_identity(address){
            Ok(id)=>self.identities.get(&id).copied().map(Some).ok_or("missing physical identity"),
            Err(crate::umcl_v27::Error::Unmapped)=>Ok(None),
            Err(_)=>Err("ledger lookup failed"),
        }
    }
    // Preserve legacy identity ABI (section generation, byte offset).
    // An observed candidate must agree with the existing mapping table;
    // uncovered views do not imply absent memory. Any disagreement disables
    // the candidate for this process.
    fn checked_page(&mut self,address:u64,legacy:Option<(u64,u64)>)->Result<Option<(u64,u64)>, &'static str>{
        match self.resolve(address)?{
            Some(candidate) if Some(candidate)==legacy=>{self.checked+=1;Ok(Some(candidate))}
            Some(_)=>Err("canonical identity disagrees with legacy"),
            None=>{self.uncovered+=1;Ok(legacy)}
        }
    }
}
static STATE:OnceLock<Mutex<Observer>>=OnceLock::new();
fn enabled()->bool{
    static ENABLED:OnceLock<bool>=OnceLock::new();
    *ENABLED.get_or_init(||std::env::var_os("VICTORY_V27_OBSERVE").is_some_and(|v|v=="1"))
}
fn event(f:impl FnOnce(&mut Observer)->Result<(), &'static str>){
    if !enabled(){return;}
    let mut state=STATE.get_or_init(||Mutex::new(Observer::new())).lock().unwrap_or_else(|e|e.into_inner());
    if state.failed{return;}
    if let Err(reason)=f(&mut state){
        state.failed=true;
        tracing::warn!(reason,"V27 observer stopped: model mismatch; legacy path unchanged");
        return;
    }
    let s=state.ledger.snapshot();
    if s.physical_pages!=state.keys.len() || s.physical_pages!=state.identities.len(){
        state.failed=true;
        tracing::warn!("V27 observer stopped: physical count mismatch");
        return;
    }
    let events=state.mapped+state.removed;
    if events<=8 || events%256==0{
        tracing::info!(events, mapped=state.mapped, removed=state.removed, skipped=state.skipped,
            virtual_pages=s.mapped_pages, physical_pages=s.physical_pages,
            aliases=s.mapped_pages.saturating_sub(s.physical_pages),
            "V27 section mapping observer (logical, not resident bytes)");
    }
}
pub(crate) fn mapped(base:usize,bytes:usize,generation:u64,offset:u64){
    event(|s|s.map(base as u64,bytes as u64,generation,offset));
}
pub(crate) fn removed(base:usize){event(|s|s.remove(base as u64));}

// Call while the legacy VIEWS read lock is held. Lock order matches mapping
// notifications (VIEWS -> observer). Never call back into VIEWS from here.
// Opt-in only; no extra observer lock or allocation on the disabled path.
pub(crate) fn canonical_page(address:usize,legacy:Option<(u64,u64)>)->Option<(u64,u64)>{
    if !enabled(){return legacy;}
    let Some(state)=STATE.get() else{return legacy;};
    let mut state=state.lock().unwrap_or_else(|e|e.into_inner());
    if state.failed{return legacy;}
    match state.checked_page(address as u64,legacy){
        Ok(candidate)=>{
            let total=state.checked+state.uncovered;
            if total.is_power_of_two() || total%65536==0 {
                tracing::info!(verified=state.checked,uncovered=state.uncovered,
                    "V27 canonical identity lookup");
            }
            candidate
        }
        Err(reason)=>{
            state.failed=true;
            tracing::warn!(reason,"V27 observer stopped: canonical lookup mismatch; legacy path retained");
            legacy
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn partial_overlap_alias_and_generation_reuse(){
        let mut o=Observer::new();
        o.map(PAGE,2*PAGE,1,0).unwrap();
        o.map(4*PAGE,2*PAGE,1,PAGE).unwrap();
        assert_eq!(o.ledger.snapshot().physical_pages,3);
        assert_eq!(o.ledger.snapshot().mapped_pages,4);
        o.remove(PAGE).unwrap();
        assert_eq!(o.ledger.snapshot().physical_pages,2);
        o.map(PAGE,2*PAGE,2,0).unwrap();
        assert_eq!(o.ledger.snapshot().physical_pages,4);
        o.remove(4*PAGE).unwrap();o.remove(PAGE).unwrap();
        assert_eq!(o.ledger.snapshot().mapped_pages,0);
        assert_eq!(o.ledger.snapshot().physical_pages,0);
    }
    #[test]
    fn canonical_resolution_checks_aliases_and_lifetime(){
        let mut o=Observer::new();
        o.map(PAGE,2*PAGE,1,0).unwrap();
        o.map(8*PAGE,PAGE,1,PAGE).unwrap();
        let old=o.ledger.physical_identity(2*PAGE).unwrap();
        assert_eq!(o.ledger.physical_identity(8*PAGE),Ok(old));
        assert_eq!(o.checked_page(8*PAGE,Some((1,PAGE))),Ok(Some((1,PAGE))));
        assert_eq!(o.checked_page(8*PAGE,Some((2,PAGE))),Err("canonical identity disagrees with legacy"));
        assert_eq!(o.checked_page(99*PAGE,Some((9,0))),Ok(Some((9,0))));
        o.remove(PAGE).unwrap();
        assert_eq!(o.resolve(8*PAGE),Ok(Some((1,PAGE))));
        o.remove(8*PAGE).unwrap();
        assert!(!o.identities.contains_key(&old));
        o.map(8*PAGE,PAGE,2,0).unwrap();
        assert_ne!(o.ledger.physical_identity(8*PAGE),Ok(old));
        assert_eq!(o.resolve(8*PAGE),Ok(Some((2,0))));
        assert_eq!(o.checked,1);assert_eq!(o.uncovered,1);
    }
    #[test]
    fn unaligned_views_do_not_claim_coverage(){
        let mut o=Observer::new();o.map(PAGE,PAGE-1,1,0).unwrap();
        assert_eq!(o.skipped,1);o.remove(PAGE).unwrap();
        assert_eq!(o.ledger.snapshot().physical_pages,0);
    }
}
