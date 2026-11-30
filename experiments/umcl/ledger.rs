//! Experimental platform-independent canonical memory ledger.
//! No GPU operations are performed here. Callers must enforce actual fences
//! and transfers before reporting completion. One serialized timeline in v0.1.
use std::collections::BTreeMap;

pub const PAGE: u64 = 65536;
pub const LARGE: u64 = 64 * PAGE;
pub const LIMIT: u64 = 1 << 40;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error { Alignment, Bounds, Conflict, Missing, Busy, Fence, Overflow }
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Owner { Cpu, Gpu, Shared }
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct State { pub owner: Owner, pub version: u64, pub pending: Option<u64> }
pub struct Ledger {
    mappings: BTreeMap<u64,u64>,
    pages: BTreeMap<u64,State>,
    completed: u64,
    submitted: u64,
}
impl Default for Ledger {
    fn default() -> Self { Self { mappings:BTreeMap::new(), pages:BTreeMap::new(), completed:0, submitted:0 } }
}
fn range(start:u64, len:u64, alignment:u64) -> Result<std::ops::Range<u64>,Error> {
    if len == 0 || start % alignment != 0 || len % alignment != 0 { return Err(Error::Alignment); }
    let end=start.checked_add(len).ok_or(Error::Overflow)?;
    if end>LIMIT { return Err(Error::Bounds); }
    Ok(start/PAGE..end/PAGE)
}
impl Ledger {
    pub fn map(&mut self, va:u64, physical:u64, len:u64, large:bool)->Result<(),Error>{
        let a=if large { LARGE } else { PAGE };
        let v=range(va,len,a)?;
        let p=range(physical,len,a)?;
        if v.clone().any(|i|self.mappings.contains_key(&i)){return Err(Error::Conflict);}
        for (i,j) in v.zip(p) {
            self.mappings.insert(i,j);
            self.pages.entry(j).or_insert(State{owner:Owner::Cpu,version:0,pending:None});
        }
        Ok(())
    }
    pub fn resolve(&self, va:u64)->Result<u64,Error>{
        if va>=LIMIT{return Err(Error::Bounds);}
        self.mappings.get(&(va/PAGE)).map(|p|p*PAGE+va%PAGE).ok_or(Error::Missing)
    }
    pub fn state(&self, va:u64)->Result<State,Error>{Ok(self.pages[&(self.resolve(va)?/PAGE)])}
    pub fn unmap(&mut self, va:u64,len:u64)->Result<(),Error>{
        let r=range(va,len,PAGE)?;
        for i in r.clone(){
            let p=self.mappings.get(&i).ok_or(Error::Missing)?;
            if self.pages[p].pending.is_some(){return Err(Error::Busy);}
        }
        for i in r {self.mappings.remove(&i);}
        // Physical lifetime is explicit; unmapping never destroys alias data.
        Ok(())
    }
    pub fn release(&mut self, physical:u64)->Result<(),Error>{
        let p=range(physical,PAGE,PAGE)?.start;
        if self.mappings.values().any(|&x|x==p){return Err(Error::Busy);}
        let s=self.pages.get(&p).ok_or(Error::Missing)?;
        if s.pending.is_some(){return Err(Error::Busy);}
        self.pages.remove(&p); Ok(())
    }
    pub fn cpu_write(&mut self, va:u64)->Result<(),Error>{
        let p=self.resolve(va)?/PAGE;
        let s=self.pages.get_mut(&p).ok_or(Error::Missing)?;
        if s.pending.is_some() || s.owner==Owner::Gpu{return Err(Error::Busy);}
        s.version=s.version.checked_add(1).ok_or(Error::Overflow)?;
        s.owner=Owner::Cpu;Ok(())
    }
    // Caller confirms a real copy completed (or coherent physical backing).
    pub fn confirm_shared(&mut self,va:u64,version:u64)->Result<(),Error>{
        let p=self.resolve(va)?/PAGE;
        let s=self.pages.get_mut(&p).ok_or(Error::Missing)?;
        if s.pending.is_some(){return Err(Error::Busy);}
        if s.version!=version{return Err(Error::Conflict);}
        s.owner=Owner::Shared;Ok(())
    }
    // GPU writes require synchronized input. One fence per write in v0.1.
    pub fn gpu_write(&mut self,va:u64,fence:u64)->Result<(),Error>{
        let p=self.resolve(va)?/PAGE;
        let s=self.pages.get_mut(&p).ok_or(Error::Missing)?;
        if s.pending.is_some() || s.owner==Owner::Cpu{return Err(Error::Busy);}
        if fence<=self.submitted{return Err(Error::Fence);}
        s.version=s.version.checked_add(1).ok_or(Error::Overflow)?;
        s.owner=Owner::Gpu;s.pending=Some(fence);self.submitted=fence;Ok(())
    }
    pub fn complete(&mut self,fence:u64)->Result<(),Error>{
        if fence<self.completed || fence>self.submitted{return Err(Error::Fence);}
        self.completed=fence;
        for s in self.pages.values_mut(){if s.pending.is_some_and(|f|f<=fence){s.pending=None;}}
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn alias_and_fences(){
        let mut m=Ledger::default();
        m.map(0,0,LARGE,true).unwrap();m.map(LARGE,0,LARGE,true).unwrap();
        m.cpu_write(17).unwrap();assert_eq!(m.state(LARGE+17).unwrap().version,1);
        assert_eq!(m.gpu_write(LARGE,1),Err(Error::Busy));
        m.confirm_shared(0,1).unwrap();m.gpu_write(LARGE,1).unwrap();
        assert_eq!(m.cpu_write(0),Err(Error::Busy));assert_eq!(m.unmap(0,PAGE),Err(Error::Busy));
        assert_eq!(m.complete(2),Err(Error::Fence));m.complete(1).unwrap();
        assert_eq!(m.cpu_write(0),Err(Error::Busy));assert_eq!(m.confirm_shared(0,1),Err(Error::Conflict));
        m.confirm_shared(0,2).unwrap();m.cpu_write(0).unwrap();
        assert_eq!(m.state(LARGE).unwrap().version,3);
    }
    #[test] fn transactional_errors(){
        let mut m=Ledger::default();m.map(PAGE,0,PAGE,false).unwrap();
        assert_eq!(m.map(0,0,2*PAGE,false),Err(Error::Conflict));
        assert_eq!(m.resolve(0),Err(Error::Missing));
        assert_eq!(m.unmap(PAGE,2*PAGE),Err(Error::Missing));
        assert_eq!(m.resolve(PAGE),Ok(0));assert_eq!(m.map(1,0,PAGE,false),Err(Error::Alignment));
        assert_eq!(m.map(LIMIT,0,PAGE,false),Err(Error::Bounds));
        assert_eq!(m.map(0,u64::MAX-PAGE+1,PAGE,false),Err(Error::Overflow));
    }
    #[test] fn harsh_alias_churn(){
        let mut m=Ledger::default();let mut seed=123456789u64;
        m.map(0,0,LARGE,true).unwrap();m.map(LARGE,0,LARGE,true).unwrap();
        let mut versions=[0u64;64];
        for fence in 1..=100_000u64 {
            seed^=seed<<13;seed^=seed>>7;seed^=seed<<17;
            let i=(seed%64) as usize;let a=i as u64*PAGE;let b=a+LARGE;
            m.cpu_write(a).unwrap();versions[i]+=1;
            m.confirm_shared(b,versions[i]).unwrap();m.gpu_write(b,fence).unwrap();versions[i]+=1;
            assert_eq!(m.cpu_write(a),Err(Error::Busy));m.complete(fence).unwrap();
            m.confirm_shared(a,versions[i]).unwrap();assert_eq!(m.state(b).unwrap().version,versions[i]);
            m.unmap(b,PAGE).unwrap();m.map(b,a,PAGE,false).unwrap();
        }
        for (i,v) in versions.into_iter().enumerate(){assert_eq!(m.state(i as u64*PAGE).unwrap().version,v);}
    }
    #[test] fn lifetime(){
        let mut m=Ledger::default();m.map(0,0,PAGE,false).unwrap();m.map(PAGE,0,PAGE,false).unwrap();
        m.cpu_write(0).unwrap();m.unmap(0,PAGE).unwrap();assert_eq!(m.release(0),Err(Error::Busy));
        assert_eq!(m.state(PAGE).unwrap().version,1);m.unmap(PAGE,PAGE).unwrap();m.release(0).unwrap();
        m.map(0,0,PAGE,false).unwrap();assert_eq!(m.state(0).unwrap().version,0);
    }
}
