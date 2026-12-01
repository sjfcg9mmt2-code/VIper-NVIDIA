//! V27 reusable page-slot allocator, shared by future backing adapters.
//! Metadata only: the owner must retain the actual heap until every
//! outstanding command has retired. No unsafe code or platform dependency.
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lease { start: u32, count: u32, generation: u64 }
impl Lease {
    pub fn offset(self) -> u64 { u64::from(self.start) * 65536 }
    pub fn bytes(self) -> u64 { u64::from(self.count) * 65536 }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PoolError { Empty, Exhausted, Overflow, Invalid, Busy, Fence }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fence { pub queue: u64, pub value: u64 }
struct Allocation { lease: Lease, fence: Option<Fence> }
pub struct Pool {
    capacity: u32,
    free: BTreeMap<u32, u32>,
    live: BTreeMap<u32, Allocation>,
    serial: u64,
}
impl Pool {
    pub fn new(pages: u32) -> Self {
        let mut free = BTreeMap::new();
        if pages != 0 { free.insert(0, pages); }
        Self { capacity: pages, free, live: BTreeMap::new(), serial: 1 }
    }
    pub fn allocate(&mut self, count: u32) -> Result<Lease, PoolError> {
        if count == 0 { return Err(PoolError::Empty); }
        let (&start, &available) = self.free.iter().filter(|(_, n)| **n >= count)
            .min_by_key(|(_, n)| **n).ok_or(PoolError::Exhausted)?;
        let next = self.serial.checked_add(1).ok_or(PoolError::Overflow)?;
        let lease = Lease { start, count, generation: self.serial };
        self.serial = next;
        self.free.remove(&start);
        if available > count { self.free.insert(start + count, available - count); }
        self.live.insert(start, Allocation { lease, fence: None });
        Ok(lease)
    }
    fn allocation(&mut self, lease: Lease) -> Result<&mut Allocation, PoolError> {
        self.live.get_mut(&lease.start).filter(|a| a.lease == lease).ok_or(PoolError::Invalid)
    }
    // A lease is exclusive while a single submission is outstanding. The
    // backend must not submit overlapping GPU work on the same lease.
    pub fn submitted(&mut self, lease: Lease, fence: Fence) -> Result<(), PoolError> {
        if fence.value == 0 || fence.value == u64::MAX { return Err(PoolError::Fence); }
        let a = self.allocation(lease)?;
        if a.fence.is_some() { return Err(PoolError::Busy); }
        a.fence = Some(fence);
        Ok(())
    }
    pub fn completed(&mut self, lease: Lease, fence: Fence) -> Result<(), PoolError> {
        let a = self.allocation(lease)?;
        let expected = a.fence.ok_or(PoolError::Fence)?;
        if expected.queue != fence.queue || fence.value < expected.value || fence.value == u64::MAX {
            return Err(PoolError::Fence);
        }
        a.fence = None;
        Ok(())
    }
    pub fn release(&mut self, lease: Lease) -> Result<(), PoolError> {
        if self.allocation(lease)?.fence.is_some() { return Err(PoolError::Busy); }
        self.live.remove(&lease.start);
        let (mut start, mut count) = (lease.start, lease.count);
        if let Some((&left, &n)) = self.free.range(..start).next_back() {
            if left + n == start { self.free.remove(&left); start = left; count += n; }
        }
        if let Some(&n) = self.free.get(&(start + count)) {
            self.free.remove(&(start + count)); count += n;
        }
        self.free.insert(start, count);
        Ok(())
    }
    pub fn free_pages(&self) -> u64 { self.free.values().map(|n| u64::from(*n)).sum() }
    pub fn largest_free(&self) -> u32 { self.free.values().copied().max().unwrap_or(0) }
    pub fn capacity(&self) -> u32 { self.capacity }
}

// Half-open dirty byte ranges, merged only when overlapping or adjacent.
// Keep untouched bytes out of the copy plan. Capacity bounds are checked
// before mutation. Caller may clear only after the corresponding copy retires.
pub struct Dirty { size: u64, ranges: BTreeMap<u64, u64> }
impl Dirty {
    pub fn new(size: u64) -> Self { Self { size, ranges: BTreeMap::new() } }
    pub fn mark(&mut self, start: u64, len: u64) -> Result<(), PoolError> {
        if len == 0 { return Err(PoolError::Empty); }
        let mut end = start.checked_add(len).ok_or(PoolError::Overflow)?;
        if end > self.size { return Err(PoolError::Invalid); }
        let mut start = start;
        if let Some((&s, &e)) = self.ranges.range(..=start).next_back() {
            if e >= start { start = s; end = end.max(e); self.ranges.remove(&s); }
        }
        loop {
            let next = self.ranges.range(start..).next().map(|(&s,&e)|(s,e));
            match next {
                Some((s,e)) if s <= end => { self.ranges.remove(&s); end = end.max(e); }
                _ => break,
            }
        }
        self.ranges.insert(start,end);
        Ok(())
    }
    pub fn spans(&self) -> impl Iterator<Item=(u64,u64)> + '_ {
        self.ranges.iter().map(|(&s,&e)|(s,e-s))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fragmentation_and_coalescing() {
        let mut p=Pool::new(16);
        let a=p.allocate(4).unwrap(); let b=p.allocate(4).unwrap();
        let c=p.allocate(4).unwrap(); let d=p.allocate(4).unwrap();
        p.release(a).unwrap(); p.release(c).unwrap();
        assert_eq!(p.free_pages(),8); assert_eq!(p.largest_free(),4);
        assert_eq!(p.allocate(5),Err(PoolError::Exhausted));
        p.release(b).unwrap(); p.release(d).unwrap();
        assert_eq!(p.largest_free(),p.capacity());
        let new=p.allocate(16).unwrap();
        assert_eq!(new.offset(),0); assert_eq!(new.bytes(),16*65536);
        assert_eq!(p.release(a),Err(PoolError::Invalid));
    }
    #[test]
    fn retirement_prevents_reuse() {
        let mut p=Pool::new(1); let a=p.allocate(1).unwrap();
        p.submitted(a,Fence{queue:3,value:7}).unwrap();
        assert_eq!(p.release(a),Err(PoolError::Busy));
        assert_eq!(p.allocate(1),Err(PoolError::Exhausted));
        assert_eq!(p.completed(a,Fence{queue:4,value:8}),Err(PoolError::Fence));
        assert_eq!(p.completed(a,Fence{queue:3,value:6}),Err(PoolError::Fence));
        p.completed(a,Fence{queue:3,value:7}).unwrap(); p.release(a).unwrap();
        assert_eq!(p.free_pages(),1);
    }
    #[test]
    fn randomized_allocation_churn() {
        let mut p=Pool::new(256); let mut active=Vec::<Lease>::new();
        let mut occupied=[false;256]; let mut seed=0x123456789abcdef_u64;
        for _ in 0..100_000 {
            seed^=seed<<13;seed^=seed>>7;seed^=seed<<17;
            if seed%3==0 && !active.is_empty() {
                let a=active.swap_remove(seed as usize%active.len());
                for i in a.start..a.start+a.count { assert!(occupied[i as usize]); occupied[i as usize]=false; }
                p.release(a).unwrap();
            } else if let Ok(a)=p.allocate((seed%12+1) as u32) {
                for i in a.start..a.start+a.count { assert!(!occupied[i as usize]); occupied[i as usize]=true; }
                active.push(a);
            }
            assert_eq!(p.free_pages(),occupied.iter().filter(|&&x|!x).count() as u64);
        }
        for a in active {p.release(a).unwrap();}
        assert_eq!(p.largest_free(),256);
    }
    #[test]
    fn dirty_ranges_preserve_unmodified_bytes() {
        let mut d=Dirty::new(65536);
        d.mark(100,20).unwrap();d.mark(120,10).unwrap();d.mark(200,12).unwrap();
        d.mark(105,5).unwrap();d.mark(125,10).unwrap();
        assert_eq!(d.mark(65535,2),Err(PoolError::Invalid));
        assert_eq!(d.spans().collect::<Vec<_>>(),vec![(100,35),(200,12)]);
        let mut dest=vec![0x42u8;65536];let mut source=dest.clone();source[100..135].fill(7);source[200..212].fill(9);
        for (s,n) in d.spans(){let s=s as usize;let e=s+n as usize;dest[s..e].copy_from_slice(&source[s..e]);}
        assert_eq!(dest,source);
    }
}
