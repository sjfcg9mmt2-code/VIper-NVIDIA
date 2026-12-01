//! V27 stage 3c: ownership of existing canonical arena backing slots.
//! This owns the live slot registry used by memory.rs, not D3D12 heaps.
//! A slot exposed in the shader directory is quarantined on final release
//! until a future submission adapter proves that every reference has retired.
//! CPU capture epochs are explicitly NOT GPU completion or byte versions.
use std::collections::{HashMap,HashSet};

type Key=(u64,u64);
type Slot=(usize,usize); // (copy index, CPU staging address)

#[derive(Debug,PartialEq,Eq)]
pub(crate) struct CanonicalArena {
    pub(crate) at:usize,
    pub(crate) copy:usize,
    pub(crate) refs:usize,
    pub(crate) taken:u64,
    pub(crate) initialized:bool,
    published:bool,
}
impl CanonicalArena {
    pub(crate) fn new(at:usize,copy:usize)->Self{
        Self{at,copy,refs:1,taken:0,initialized:false,published:false}
    }
    pub(crate) fn needs_capture(&self,wrote:Option<u64>)->bool{
        !self.initialized || self.taken==0 || wrote.is_none_or(|w|w>self.taken)
    }
    pub(crate) fn captured(&mut self,epoch:Option<u64>){
        self.initialized=true;
        if let Some(epoch)=epoch{self.taken=self.taken.max(epoch);}
    }
    pub(crate) fn attach(&mut self){self.refs=self.refs.checked_add(1).expect("arena alias overflow");}
    pub(crate) fn detach(&mut self)->bool{self.refs=self.refs.checked_sub(1).expect("arena alias underflow");self.refs==0}
    fn slot(&self)->Slot{(self.copy,self.at)}
}

#[derive(Default)]
pub(crate) struct Ownership {
    live:HashMap<Key,CanonicalArena>,
    active:HashSet<Slot>,
    quarantined:HashSet<Slot>,
}
impl Ownership {
    pub(crate) fn contains_key(&self,key:&Key)->bool{self.live.contains_key(key)}
    pub(crate) fn get(&self,key:&Key)->Option<&CanonicalArena>{self.live.get(key)}
    pub(crate) fn get_mut(&mut self,key:&Key)->Option<&mut CanonicalArena>{self.live.get_mut(key)}
    pub(crate) fn values(&self)->impl Iterator<Item=&CanonicalArena>{self.live.values()}
    pub(crate) fn len(&self)->usize{self.live.len()}
    pub(crate) fn quarantined(&self)->usize{self.quarantined.len()}
    // Snapshot only slot addresses; no release is permitted here.
    pub(crate) fn retired_slots(&self)->impl Iterator<Item=(usize,usize)>+'_{
        self.quarantined.iter().copied()
    }
    // Reserve ownership before capture or directory publication. The slot
    // came from the legacy free list; detect a conflicting slot explicitly.
    pub(crate) fn reserve(&mut self,key:Key,at:usize,copy:usize)->bool{
        let slot=(copy,at);
        if self.live.contains_key(&key)||self.active.contains(&slot)||self.quarantined.contains(&slot){return false;}
        self.active.insert(slot);
        self.live.insert(key,CanonicalArena::new(at,copy));
        true
    }
    pub(crate) fn publish(&mut self,key:Key)->bool{
        let Some(b)=self.live.get_mut(&key) else{return false;};
        if !b.initialized || b.published{return false;}
        b.published=true;true
    }
    pub(crate) fn attach(&mut self,key:Key)->Option<(usize,usize,u64)>{
        let b=self.live.get_mut(&key)?;
        if !b.initialized||!b.published{return None;}
        b.attach();Some((b.at,b.copy,b.taken))
    }
    // Only an unpublished single-reference reservation can return to the
    // legacy free list. A published slot must follow final-release quarantine.
    pub(crate) fn abort(&mut self,key:Key)->Option<Slot>{
        let b=self.live.get(&key)?;
        if b.published||b.refs!=1{return None;}
        let slot=b.slot();
        self.live.remove(&key);self.active.remove(&slot);Some(slot)
    }
    pub(crate) fn release(&mut self,key:Key)->bool{
        let Some(b)=self.live.get_mut(&key) else{return false;};
        if !b.published||b.refs==0{return false;}
        if !b.detach(){return true;}
        let slot=b.slot();
        self.live.remove(&key);self.active.remove(&slot);
        self.quarantined.insert(slot);true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn umcl_v27_backing_publication_and_alias_retirement(){
        let mut o=Ownership::default();let key=(1,0);
        assert!(o.reserve(key,65536,2));
        assert!(o.attach(key).is_none());assert!(!o.publish(key));
        o.get_mut(&key).unwrap().captured(Some(3));
        assert!(o.publish(key));assert!(o.abort(key).is_none());
        assert_eq!(o.attach(key),Some((65536,2,3)));
        assert!(o.release(key));assert_eq!(o.quarantined(),0);
        assert!(o.release(key));assert_eq!(o.quarantined(),1);
        assert!(!o.reserve((2,0),65536,2));
        assert!(!o.release(key));
    }
    #[test]
    fn umcl_v27_backing_unpublished_abort_is_reusable(){
        let mut o=Ownership::default();
        assert!(o.reserve((1,0),65536,2));
        assert!(!o.reserve((1,65536),65536,2));
        assert_eq!(o.abort((1,0)),Some((2,65536)));
        assert_eq!(o.quarantined(),0);
        assert!(o.reserve((2,0),65536,2));
        assert_eq!(o.get(&(2,0)).unwrap().taken,0);
    }
    #[test]
    fn umcl_v27_backing_capture_epoch_does_not_publish(){
        let mut o=Ownership::default();let key=(1,0);
        assert!(o.reserve(key,0,0));
        o.get_mut(&key).unwrap().captured(Some(100));
        assert!(o.attach(key).is_none());
        assert!(o.publish(key));
        assert_eq!(o.attach(key),Some((0,0,100)));
        assert!(!o.get(&key).unwrap().needs_capture(Some(100)));
        assert!(o.get(&key).unwrap().needs_capture(Some(101)));
    }
}
