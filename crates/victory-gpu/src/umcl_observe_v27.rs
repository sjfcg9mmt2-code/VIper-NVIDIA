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
    mapped: u64,
    removed: u64,
    skipped: u64,
    failed: bool,
}
impl Observer {
    fn new() -> Self {
        Self { ledger: Ledger::new(MAX_PAGES as u64*PAGE,0),
            keys:BTreeMap::new(), ranges:BTreeMap::new(),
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
            self.keys.entry(key).or_default().insert(va);
        }
        self.ranges.insert(base,(bytes,generation,offset));
        self.mapped+=1;Ok(())
    }
    fn remove(&mut self,base:u64)->Result<(), &'static str>{
        let Some((bytes,generation,offset))=self.ranges.remove(&base) else{return Ok(());};
        for delta in (0..bytes).step_by(PAGE as usize){
            let va=base+delta;let key=(generation,offset+delta);
            self.ledger.unmap(va).map_err(|_|"unmap conflict")?;
            let set=self.keys.get_mut(&key).ok_or("missing key")?;
            if !set.remove(&va){return Err("missing alias");}
            if set.is_empty(){self.keys.remove(&key);}
        }
        self.removed+=1;Ok(())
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
    if s.physical_pages!=state.keys.len(){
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
    fn unaligned_views_do_not_claim_coverage(){
        let mut o=Observer::new();o.map(PAGE,PAGE-1,1,0).unwrap();
        assert_eq!(o.skipped,1);o.remove(PAGE).unwrap();
        assert_eq!(o.ledger.snapshot().physical_pages,0);
    }
}
