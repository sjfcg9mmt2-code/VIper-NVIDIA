//! Experimental canonical backing and asynchronous migration state machine.
//! Not connected to live GPU resources. Completion must be reported only
//! after the corresponding hardware fence has actually completed.
use std::collections::BTreeMap;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Location { Cpu, Gpu }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ticket { pub page: u64, pub version: u64, pub target: Location, pub fence: u64 }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error { Unknown, Busy, Duplicate, Overflow, Stale, NotComplete }
#[derive(Debug)]
struct Page { version: u64, owner: Location, pending: Option<Ticket>, readers: u64 }
#[derive(Default)]
pub struct Ledger { aliases: BTreeMap<u64,u64>, pages: BTreeMap<u64,Page>, last_fence: u64 }
impl Ledger {
    pub fn create(&mut self, physical: u64) -> Result<(),Error> {
        if self.pages.contains_key(&physical) { return Err(Error::Duplicate); }
        self.pages.insert(physical,Page { version:0, owner:Location::Cpu, pending:None, readers:0 }); Ok(())
    }
    pub fn alias(&mut self, virtual_page:u64, physical:u64)->Result<(),Error>{
        if !self.pages.contains_key(&physical) { return Err(Error::Unknown); }
        if self.aliases.contains_key(&virtual_page) { return Err(Error::Duplicate); }
        self.aliases.insert(virtual_page,physical); Ok(())
    }
    fn id(&self,v:u64)->Result<u64,Error>{self.aliases.get(&v).copied().ok_or(Error::Unknown)}
    pub fn state(&self,v:u64)->Result<(Location,u64),Error>{
        let p=&self.pages[&self.id(v)?]; Ok((p.owner,p.version))
    }
    pub fn acquire_read(&mut self,v:u64,location:Location)->Result<(),Error>{
        let id=self.id(v)?; let p=self.pages.get_mut(&id).unwrap();
        if p.pending.is_some() || p.owner!=location {return Err(Error::Busy);}
        p.readers=p.readers.checked_add(1).ok_or(Error::Overflow)?; Ok(())
    }
    pub fn release_read(&mut self,v:u64)->Result<(),Error>{
        let id=self.id(v)?; let p=self.pages.get_mut(&id).unwrap();
        p.readers=p.readers.checked_sub(1).ok_or(Error::Stale)?; Ok(())
    }
    pub fn write(&mut self,v:u64,location:Location)->Result<u64,Error>{
        let id=self.id(v)?; let p=self.pages.get_mut(&id).unwrap();
        if p.pending.is_some() || p.readers!=0 || p.owner!=location {return Err(Error::Busy);}
        p.version=p.version.checked_add(1).ok_or(Error::Overflow)?; Ok(p.version)
    }
    // One monotonically increasing copy queue timeline. Source remains
    // authoritative until completion; readers/writes are blocked in flight.
    pub fn schedule(&mut self,v:u64,target:Location)->Result<Ticket,Error>{
        let id=self.id(v)?; let p=self.pages.get_mut(&id).unwrap();
        if p.pending.is_some() || p.readers!=0 || p.owner==target {return Err(Error::Busy);}
        let fence=self.last_fence.checked_add(1).ok_or(Error::Overflow)?;
        let t=Ticket {page:id,version:p.version,target,fence};
        p.pending=Some(t); self.last_fence=fence; Ok(t)
    }
    pub fn complete(&mut self,t:Ticket,completed_fence:u64)->Result<(),Error>{
        let p=self.pages.get_mut(&t.page).ok_or(Error::Unknown)?;
        if p.pending!=Some(t) || p.version!=t.version {return Err(Error::Stale);}
        if completed_fence<t.fence {return Err(Error::NotComplete);}
        p.owner=t.target; p.pending=None; Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn ledger()->Ledger{let mut l=Ledger::default();l.create(7).unwrap();l.alias(1,7).unwrap();l.alias(2,7).unwrap();l}
    #[test] fn alias_versions_and_fences(){
        let mut l=ledger();assert_eq!(l.write(1,Location::Cpu),Ok(1));
        assert_eq!(l.state(2),Ok((Location::Cpu,1)));
        let t=l.schedule(2,Location::Gpu).unwrap();
        assert_eq!(l.write(1,Location::Cpu),Err(Error::Busy));
        assert_eq!(l.complete(t,0),Err(Error::NotComplete));
        assert_eq!(l.state(1),Ok((Location::Cpu,1)));
        l.complete(t,t.fence).unwrap();assert_eq!(l.state(1),Ok((Location::Gpu,1)));
        assert_eq!(l.complete(t,t.fence),Err(Error::Stale));
    }
    #[test] fn readers_block_migration(){
        let mut l=ledger();l.acquire_read(1,Location::Cpu).unwrap();
        assert_eq!(l.schedule(2,Location::Gpu),Err(Error::Busy));
        l.release_read(1).unwrap();assert!(l.schedule(2,Location::Gpu).is_ok());
    }
    #[test] fn round_trip(){
        let mut l=ledger();for i in 1..10001 {
            let (_,v)=l.state(1).unwrap();let (src,_)=l.state(2).unwrap();
            assert_eq!(l.write(1,src),Ok(v+1));
            let dst=if src==Location::Cpu{Location::Gpu}else{Location::Cpu};
            let t=l.schedule(2,dst).unwrap();assert_eq!(t.fence,i);
            l.complete(t,i).unwrap();assert_eq!(l.state(1),Ok((dst,i)));
        }
    }
}
