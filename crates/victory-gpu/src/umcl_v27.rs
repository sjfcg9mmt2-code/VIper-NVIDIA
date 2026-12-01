//! V27 canonical memory ledger. Platform-independent, deliberately not wired to
//! production D3D12 until the backing allocator and submission adapter are ready.
//! One record per physical 64 KiB page; virtual aliases share the record.
//! Versions are published only after the appropriate queue has completed.
//! All mutations require exclusive ledger access. A backend must serialize
//! these calls and supply real completed fence values, not submitted values.
//! This is metadata, not a physical allocator; a successful reservation must
//! still be backed by an actual D3D12 allocation before submitting a transfer.

use std::collections::HashMap;

pub const PAGE: u64 = 64 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Side { Host, Device }
impl Side {
    fn ix(self) -> usize { match self { Self::Host => 0, Self::Device => 1 } }
    fn other(self) -> Self { match self { Self::Host => Self::Device, Self::Device => Self::Host } }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error { Alignment, Overflow, Empty, AlreadyMapped, Unmapped, Budget, Busy,
    Missing, Stale, NotEvictable, InvalidTicket, AlreadySubmitted, NotSubmitted, Fence }
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    Read(Side),
    // Partial writes require the complete current page at this side.
    Write(Side),
    // Only valid when the backend guarantees an ENTIRE page overwrite.
    FullOverwrite(Side),
    CopyTo(Side),
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fence { pub queue: u64, pub value: u64 }
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ticket { page: u64, serial: u64 }
#[derive(Debug, Clone, Copy)]
struct Pending { serial: u64, access: Access, reserved: bool, fence: Option<Fence> }
#[derive(Debug)]
struct Physical {
    aliases: u64,
    version: u64,
    copies: [Option<u64>; 2],
    pending: Option<Pending>,
}
impl Physical {
    fn current(&self, side: Side) -> bool { self.copies[side.ix()] == Some(self.version) }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Snapshot {
    pub physical_pages: usize,
    pub mapped_pages: usize,
    pub committed: [u64; 2],
    pub pending_pages: usize,
}
pub struct Ledger {
    virtual_pages: HashMap<u64, u64>,
    pages: HashMap<u64, Physical>,
    next_page: u64,
    next_ticket: u64,
    budget: [u64; 2],
    committed: [u64; 2],
    pending_pages: usize,
}

impl Ledger {
    pub fn new(host_bytes: u64, device_bytes: u64) -> Self {
        Self { virtual_pages: HashMap::new(), pages: HashMap::new(), next_page: 1,
            next_ticket: 1, budget: [host_bytes, device_bytes], committed: [0; 2],
            pending_pages: 0 }
    }
    fn address(address: u64) -> Result<u64, Error> {
        if address % PAGE != 0 { return Err(Error::Alignment); }
        Ok(address / PAGE)
    }
    fn id(&self, address: u64) -> Result<u64, Error> {
        self.virtual_pages.get(&Self::address(address)?).copied().ok_or(Error::Unmapped)
    }
    fn reserve(&mut self, side: Side, bytes: u64) -> Result<(), Error> {
        let i = side.ix();
        let total = self.committed[i].checked_add(bytes).ok_or(Error::Overflow)?;
        if total > self.budget[i] { return Err(Error::Budget); }
        self.committed[i] = total;
        Ok(())
    }
    pub fn set_budget(&mut self, side: Side, bytes: u64) {
        // Shrinking below commitment is allowed: stop growth, then let the
        // caller evict safe pages. Do not falsify already committed bytes.
        self.budget[side.ix()] = bytes;
    }
    pub fn over_budget(&self, side: Side) -> u64 {
        self.committed[side.ix()].saturating_sub(self.budget[side.ix()])
    }
    // Caller owns initialized bytes on 'side'. Map an aligned range with a
    // distinct physical page for every virtual page. Logical failures are
    // detected before mutation; actual host allocation failures are separate.
    pub fn map_range(&mut self, address: u64, bytes: u64, side: Side) -> Result<(), Error> {
        let first = Self::address(address)?;
        if bytes == 0 { return Err(Error::Empty); }
        if bytes % PAGE != 0 { return Err(Error::Alignment); }
        address.checked_add(bytes - 1).ok_or(Error::Overflow)?;
        let count = bytes / PAGE;
        let end = first.checked_add(count).ok_or(Error::Overflow)?;
        let next = self.next_page.checked_add(count).ok_or(Error::Overflow)?;
        let i = side.ix();
        if self.committed[i].checked_add(bytes).ok_or(Error::Overflow)? > self.budget[i] {
            return Err(Error::Budget);
        }
        if (first..end).any(|v| self.virtual_pages.contains_key(&v)) {
            return Err(Error::AlreadyMapped);
        }
        self.reserve(side, bytes)?;
        for (v, id) in (first..end).zip(self.next_page..next) {
            let mut copies = [None; 2]; copies[i] = Some(1);
            self.pages.insert(id, Physical { aliases: 1, version: 1, copies, pending: None });
            self.virtual_pages.insert(v, id);
        }
        self.next_page = next;
        Ok(())
    }
    pub fn alias(&mut self, original: u64, new: u64) -> Result<(), Error> {
        let id = self.id(original)?;
        let v = Self::address(new)?;
        if self.virtual_pages.contains_key(&v) { return Err(Error::AlreadyMapped); }
        let p = self.pages.get_mut(&id).unwrap();
        p.aliases = p.aliases.checked_add(1).ok_or(Error::Overflow)?;
        self.virtual_pages.insert(v, id);
        Ok(())
    }
    pub fn unmap(&mut self, address: u64) -> Result<(), Error> {
        let id = self.id(address)?;
        let v = Self::address(address)?;
        let p = self.pages.get_mut(&id).unwrap();
        // Conservatively retain all VA bindings while backend commands can
        // still reference them, not just the last alias.
        if p.pending.is_some() { return Err(Error::Busy); }
        p.aliases -= 1;
        self.virtual_pages.remove(&v);
        if p.aliases == 0 {
            let p = self.pages.remove(&id).unwrap();
            for i in 0..2 { if p.copies[i].is_some() { self.committed[i] -= PAGE; } }
        }
        Ok(())
    }
    /// Stable identity of the currently mapped physical page. Never reuse
    /// an identity after its last binding has been removed.
    pub fn physical_identity(&self, address: u64) -> Result<u64, Error> {
        self.id(address)
    }
    pub fn version(&self, address: u64, side: Side) -> Result<Option<u64>, Error> {
        let p = &self.pages[&self.id(address)?];
        Ok(p.copies[side.ix()])
    }
    // Reserve a single-page operation. An absent/stale read never becomes
    // a zero read or a dropped write. Copy from the authoritative side first.
    // Serializing operations per page is conservative, not a global GPU wait.
    pub fn plan(&mut self, address: u64, access: Access) -> Result<Ticket, Error> {
        let id = self.id(address)?;
        let p = &self.pages[&id];
        if p.pending.is_some() { return Err(Error::Busy); }
        let side = match access {
            Access::Read(s) | Access::Write(s) | Access::FullOverwrite(s) | Access::CopyTo(s) => s,
        };
        let copy = p.copies[side.ix()];
        match access {
            Access::Read(_) | Access::Write(_) => {
                if copy.is_none() { return Err(Error::Missing); }
                if !p.current(side) { return Err(Error::Stale); }
            }
            Access::CopyTo(_) => {
                if !p.current(side.other()) { return Err(Error::Stale); }
            }
            Access::FullOverwrite(_) => {}
        }
        if matches!(access, Access::Write(_) | Access::FullOverwrite(_)) {
            p.version.checked_add(1).ok_or(Error::Overflow)?;
        }
        let serial = self.next_ticket;
        let next = serial.checked_add(1).ok_or(Error::Overflow)?;
        let reserved = copy.is_none();
        if reserved { self.reserve(side, PAGE)?; }
        self.pages.get_mut(&id).unwrap().pending = Some(Pending { serial, access, reserved, fence: None });
        self.next_ticket = next;
        self.pending_pages += 1;
        Ok(Ticket { page: id, serial })
    }
    // A range reservation either succeeds for every page or rolls back all
    // its provisional reservations. Two virtual aliases of the same physical
    // page are rejected as Busy rather than accidentally issuing two writes.
    // Ticket serials consumed by rollback are intentionally never recycled.
    pub fn plan_range(&mut self, address: u64, bytes: u64, access: Access) -> Result<Vec<Ticket>, Error> {
        Self::address(address)?;
        if bytes == 0 { return Err(Error::Empty); }
        if bytes % PAGE != 0 { return Err(Error::Alignment); }
        address.checked_add(bytes - 1).ok_or(Error::Overflow)?;
        let mut tickets = Vec::new();
        for offset in (0..bytes).step_by(PAGE as usize) {
            match self.plan(address + offset, access) {
                Ok(t) => tickets.push(t),
                Err(e) => {
                    for t in tickets.drain(..) { self.cancel(t).expect("unsubmitted range reservation"); }
                    return Err(e);
                }
            }
        }
        Ok(tickets)
    }
    fn unique_tickets(tickets: &[Ticket]) -> Result<(), Error> {
        if tickets.is_empty() { return Err(Error::Empty); }
        let mut seen = std::collections::HashSet::with_capacity(tickets.len());
        for t in tickets {
            if !seen.insert(t.page) { return Err(Error::InvalidTicket); }
        }
        Ok(())
    }
    // Publish one actual submission fence for a batch. Validate all entries
    // first so a malformed batch cannot partly change its submission state.
    pub fn submit_batch(&mut self, tickets: &[Ticket], fence: Fence) -> Result<(), Error> {
        Self::unique_tickets(tickets)?;
        if fence.value == 0 || fence.value == u64::MAX { return Err(Error::Fence); }
        for &t in tickets {
            if self.pending(t)?.fence.is_some() { return Err(Error::AlreadySubmitted); }
        }
        for &t in tickets { self.submitted(t, fence)?; }
        Ok(())
    }
    pub fn complete_batch(&mut self, tickets: &[Ticket], completed: Fence) -> Result<(), Error> {
        Self::unique_tickets(tickets)?;
        for &t in tickets {
            let expected = self.pending(t)?.fence.ok_or(Error::NotSubmitted)?;
            if completed.queue != expected.queue || completed.value < expected.value
                || completed.value == u64::MAX { return Err(Error::Fence); }
        }
        for &t in tickets { self.complete(t, completed)?; }
        Ok(())
    }
    fn pending(&self, t: Ticket) -> Result<Pending, Error> {
        self.pages.get(&t.page).and_then(|p| p.pending).filter(|p| p.serial == t.serial)
            .ok_or(Error::InvalidTicket)
    }
    // Only cancel a reservation before submitting actual work.
    pub fn cancel(&mut self, t: Ticket) -> Result<(), Error> {
        let p = self.pending(t)?;
        if p.fence.is_some() { return Err(Error::AlreadySubmitted); }
        if p.reserved {
            let side = match p.access {
                Access::Read(s) | Access::Write(s) | Access::FullOverwrite(s) | Access::CopyTo(s) => s,
            };
            self.committed[side.ix()] -= PAGE;
        }
        self.pages.get_mut(&t.page).unwrap().pending = None;
        self.pending_pages -= 1;
        Ok(())
    }
    pub fn submitted(&mut self, t: Ticket, fence: Fence) -> Result<(), Error> {
        let p = self.pending(t)?;
        if p.fence.is_some() { return Err(Error::AlreadySubmitted); }
        // D3D12 UINT64_MAX is device removal; zero is not a fresh submission.
        if fence.value == 0 || fence.value == u64::MAX { return Err(Error::Fence); }
        self.pages.get_mut(&t.page).unwrap().pending.as_mut().unwrap().fence = Some(fence);
        Ok(())
    }
    pub fn complete(&mut self, t: Ticket, completed: Fence) -> Result<(), Error> {
        let op = self.pending(t)?;
        let expected = op.fence.ok_or(Error::NotSubmitted)?;
        if completed.queue != expected.queue || completed.value < expected.value
            || completed.value == u64::MAX { return Err(Error::Fence); }
        let p = self.pages.get_mut(&t.page).unwrap();
        match op.access {
            Access::Read(_) => {}
            Access::Write(s) | Access::FullOverwrite(s) => {
                p.version += 1; p.copies[s.ix()] = Some(p.version);
            }
            Access::CopyTo(s) => { p.copies[s.ix()] = Some(p.version); }
        }
        p.pending = None;
        self.pending_pages -= 1;
        Ok(())
    }
    // Caller must first retire the actual backing resource after all
    // relevant queue fences. Never evict the only authoritative copy.
    pub fn evict(&mut self, address: u64, side: Side) -> Result<(), Error> {
        let id = self.id(address)?;
        let p = self.pages.get_mut(&id).unwrap();
        if p.pending.is_some() { return Err(Error::Busy); }
        if p.copies[side.ix()].is_none() { return Err(Error::Missing); }
        if !p.current(side.other()) { return Err(Error::NotEvictable); }
        p.copies[side.ix()] = None;
        self.committed[side.ix()] -= PAGE;
        Ok(())
    }
    pub fn snapshot(&self) -> Snapshot {
        Snapshot { physical_pages: self.pages.len(), mapped_pages: self.virtual_pages.len(),
            committed: self.committed, pending_pages: self.pending_pages }
    }
}

#[cfg(test)]
#[path = "umcl_pool_v27.rs"]
mod pool;

#[cfg(test)]
mod backing_tests {
    use super::*;
    // Two actual RAM slabs emulate distinct backing domains for this test.
    // Hardware fences are separately checked by the D3D12 harness; these
    // fence values are synthetic and are not GPU validation.
    #[test]
    fn canonical_ledger_and_pool_preserve_bytes_across_aliases() {
        let mut ledger=Ledger::new(8*PAGE,8*PAGE);
        let mut hp=pool::Pool::new(8);
        let mut dp=pool::Pool::new(8);
        let mut host=vec![0u8;8*PAGE as usize];
        let mut device=vec![0u8;8*PAGE as usize];
        let mut seed=0x123456789abcdef_u64;
        for iteration in 1..=256_u64 {
            let h=hp.allocate(1).unwrap();
            let d=dp.allocate(1).unwrap();
            let hs=h.offset() as usize;let ds=d.offset() as usize;
            let n=PAGE as usize;
            let va=PAGE;let alias=2*PAGE;
            ledger.map_range(va,PAGE,Side::Host).unwrap();
            ledger.alias(va,alias).unwrap();
            host[hs..hs+n].fill(iteration as u8);
            let t=ledger.plan(alias,Access::CopyTo(Side::Device)).unwrap();
            let f=Fence{queue:1,value:iteration};
            let pf=pool::Fence{queue:1,value:iteration};
            ledger.submitted(t,f).unwrap();
            hp.submitted(h,pf).unwrap();dp.submitted(d,pf).unwrap();
            assert_eq!(hp.release(h),Err(pool::PoolError::Busy));
            device[ds..ds+n].copy_from_slice(&host[hs..hs+n]);
            ledger.complete(t,f).unwrap();hp.completed(h,pf).unwrap();dp.completed(d,pf).unwrap();
            let t=ledger.plan(va,Access::Write(Side::Device)).unwrap();
            let f=Fence{queue:2,value:iteration};
            let pf=pool::Fence{queue:2,value:iteration};
            ledger.submitted(t,f).unwrap();dp.submitted(d,pf).unwrap();
            let mut oracle=host[hs..hs+n].to_vec();
            seed^=seed<<13;seed^=seed>>7;seed^=seed<<17;
            let start=seed as usize%(n-64);
            oracle[start..start+64].fill(0xa5);
            device[ds+start..ds+start+64].fill(0xa5);
            ledger.complete(t,f).unwrap();dp.completed(d,pf).unwrap();
            assert_eq!(ledger.plan(alias,Access::Read(Side::Host)),Err(Error::Stale));
            let t=ledger.plan(alias,Access::CopyTo(Side::Host)).unwrap();
            let f=Fence{queue:3,value:iteration};
            let pf=pool::Fence{queue:3,value:iteration};
            ledger.submitted(t,f).unwrap();hp.submitted(h,pf).unwrap();dp.submitted(d,pf).unwrap();
            host[hs..hs+n].copy_from_slice(&device[ds..ds+n]);
            ledger.complete(t,f).unwrap();hp.completed(h,pf).unwrap();dp.completed(d,pf).unwrap();
            assert_eq!(&host[hs..hs+n],oracle.as_slice());
            ledger.evict(va,Side::Device).unwrap();dp.release(d).unwrap();
            ledger.unmap(va).unwrap();ledger.unmap(alias).unwrap();hp.release(h).unwrap();
            assert_eq!(ledger.snapshot().committed,[0,0]);
        }
        assert_eq!(hp.free_pages(),8);assert_eq!(dp.free_pages(),8);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fence(value: u64) -> Fence { Fence { queue: 1, value } }
    fn finish(l: &mut Ledger, t: Ticket) {
        l.submitted(t, fence(1)).unwrap();
        l.complete(t, fence(1)).unwrap();
    }
    #[test]
    fn aliases_share_versions_and_cost() {
        let mut l = Ledger::new(PAGE, PAGE);
        l.map_range(0, PAGE, Side::Host).unwrap();
        l.alias(0, PAGE).unwrap();
        let t = l.plan(PAGE, Access::CopyTo(Side::Device)).unwrap(); finish(&mut l, t);
        let t = l.plan(0, Access::Write(Side::Device)).unwrap(); finish(&mut l, t);
        assert_eq!(l.version(PAGE, Side::Device), Ok(Some(2)));
        assert_eq!(l.plan(PAGE, Access::Read(Side::Host)), Err(Error::Stale));
        assert_eq!(l.snapshot().committed, [PAGE, PAGE]);
        assert_eq!(l.snapshot().physical_pages, 1);
    }
    #[test]
    fn fence_identity_and_completion() {
        let mut l = Ledger::new(PAGE, PAGE);
        l.map_range(0, PAGE, Side::Host).unwrap();
        let t = l.plan(0, Access::CopyTo(Side::Device)).unwrap();
        assert_eq!(l.version(0, Side::Device), Ok(None));
        assert_eq!(l.complete(t, fence(4)), Err(Error::NotSubmitted));
        l.submitted(t, fence(5)).unwrap();
        assert_eq!(l.cancel(t), Err(Error::AlreadySubmitted));
        assert_eq!(l.complete(t, Fence { queue: 2, value: 5 }), Err(Error::Fence));
        assert_eq!(l.complete(t, fence(4)), Err(Error::Fence));
        assert_eq!(l.complete(t, fence(u64::MAX)), Err(Error::Fence));
        assert_eq!(l.unmap(0), Err(Error::Busy));
        l.complete(t, fence(5)).unwrap();
        assert_eq!(l.complete(t, fence(6)), Err(Error::InvalidTicket));
        assert_eq!(l.version(0, Side::Device), Ok(Some(1)));
    }
    #[test]
    fn pressure_never_destroys_authoritative_bytes() {
        let mut l = Ledger::new(2 * PAGE, PAGE);
        l.map_range(0, 2 * PAGE, Side::Host).unwrap();
        assert_eq!(l.evict(0, Side::Host), Err(Error::NotEvictable));
        let t = l.plan(0, Access::CopyTo(Side::Device)).unwrap();
        assert_eq!(l.plan(PAGE, Access::CopyTo(Side::Device)), Err(Error::Budget));
        l.cancel(t).unwrap();
        assert_eq!(l.snapshot().committed[1], 0);
        let t = l.plan(PAGE, Access::CopyTo(Side::Device)).unwrap(); finish(&mut l, t);
        l.set_budget(Side::Device, 0);
        assert_eq!(l.over_budget(Side::Device), PAGE);
        l.evict(PAGE, Side::Device).unwrap();
        assert_eq!(l.over_budget(Side::Device), 0);
    }
    #[test]
    fn remap_rejects_stale_ticket() {
        let mut l = Ledger::new(PAGE, PAGE);
        l.map_range(0, PAGE, Side::Host).unwrap();
        let old = l.plan(0, Access::Read(Side::Host)).unwrap(); finish(&mut l, old);
        l.unmap(0).unwrap();
        l.map_range(0, PAGE, Side::Host).unwrap();
        let new = l.plan(0, Access::Read(Side::Host)).unwrap();
        assert_eq!(l.complete(old, fence(2)), Err(Error::InvalidTicket));
        l.cancel(new).unwrap();
    }
    #[test]
    fn map_failures_are_atomic() {
        let mut l = Ledger::new(3 * PAGE, 0);
        l.map_range(PAGE, PAGE, Side::Host).unwrap();
        let before = l.snapshot();
        assert_eq!(l.map_range(0, 2 * PAGE, Side::Host), Err(Error::AlreadyMapped));
        assert_eq!(l.map_range(2 * PAGE, 3 * PAGE, Side::Host), Err(Error::Budget));
        assert_eq!(l.map_range(1, PAGE, Side::Host), Err(Error::Alignment));
        assert_eq!(l.map_range(u64::MAX - PAGE + 1, 2 * PAGE, Side::Host), Err(Error::Overflow));
        assert_eq!(l.snapshot(), before);
    }
    #[test]
    fn missing_read_and_partial_write_are_explicit() {
        let mut l = Ledger::new(PAGE, PAGE);
        l.map_range(0, PAGE, Side::Host).unwrap();
        assert_eq!(l.plan(0, Access::Read(Side::Device)), Err(Error::Missing));
        assert_eq!(l.plan(0, Access::Write(Side::Device)), Err(Error::Missing));
        let t = l.plan(0, Access::FullOverwrite(Side::Device)).unwrap(); finish(&mut l,t);
        assert_eq!(l.plan(0, Access::Read(Side::Host)), Err(Error::Stale));
        assert_eq!(l.evict(0, Side::Device), Err(Error::NotEvictable));
        let t = l.plan(0, Access::CopyTo(Side::Host)).unwrap(); finish(&mut l,t);
        l.evict(0, Side::Device).unwrap();
        assert_eq!(l.version(0, Side::Host), Ok(Some(2)));
    }
    #[test]
    fn sixteen_gib_logical_address_space() {
        // Metadata only: no 16 GiB host allocation or GPU is required.
        let size = 16 * 1024 * 1024 * 1024_u64;
        let mut l = Ledger::new(size, 4 * PAGE);
        l.map_range(0, size, Side::Host).unwrap();
        assert_eq!(l.snapshot().physical_pages, 262144);
        assert_eq!(l.snapshot().committed, [size, 0]);
        let last = size - PAGE;
        let t = l.plan(last, Access::CopyTo(Side::Device)).unwrap(); finish(&mut l,t);
        l.evict(last, Side::Host).unwrap();
        l.unmap(last).unwrap();
        assert_eq!(l.snapshot().committed, [size - PAGE, 0]);
    }
    #[test]
    fn range_rollback_and_batch_completion() {
        let mut l = Ledger::new(4 * PAGE, 2 * PAGE);
        l.map_range(0, 4 * PAGE, Side::Host).unwrap();
        let before = l.snapshot();
        assert_eq!(l.plan_range(0, 3 * PAGE, Access::CopyTo(Side::Device)), Err(Error::Budget));
        assert_eq!(l.snapshot(), before);
        let ts = l.plan_range(0, 2 * PAGE, Access::CopyTo(Side::Device)).unwrap();
        assert_eq!(l.submit_batch(&[ts[0], ts[0]], fence(7)), Err(Error::InvalidTicket));
        l.submit_batch(&ts, fence(7)).unwrap();
        assert_eq!(l.complete_batch(&ts, fence(6)), Err(Error::Fence));
        assert_eq!(l.version(0, Side::Device), Ok(None));
        assert_eq!(l.version(PAGE, Side::Device), Ok(None));
        l.complete_batch(&ts, fence(7)).unwrap();
        assert_eq!(l.version(0, Side::Device), Ok(Some(1)));
        assert_eq!(l.version(PAGE, Side::Device), Ok(Some(1)));
    }
    #[test]
    fn repeated_churn_keeps_budget_and_lifetimes_consistent() {
        let mut l = Ledger::new(64 * PAGE, 64 * PAGE);
        for iteration in 0..1024_u64 {
            let addr = (iteration % 64) * PAGE;
            l.map_range(addr, PAGE, Side::Host).unwrap();
            let a = l.plan(addr, Access::CopyTo(Side::Device)).unwrap();
            l.submitted(a, Fence { queue: 3, value: iteration + 1 }).unwrap();
            l.complete(a, Fence { queue: 3, value: iteration + 1 }).unwrap();
            let b = l.plan(addr, Access::Write(Side::Device)).unwrap();
            l.submitted(b, Fence { queue: 7, value: iteration + 1 }).unwrap();
            l.complete(b, Fence { queue: 7, value: iteration + 1 }).unwrap();
            assert_eq!(l.version(addr, Side::Device), Ok(Some(2)));
            l.evict(addr, Side::Host).unwrap();
            l.unmap(addr).unwrap();
            assert_eq!(l.snapshot(), Snapshot { physical_pages: 0, mapped_pages: 0,
                committed: [0, 0], pending_pages: 0 });
        }
    }
    #[test]
    fn alias_unmap_reclaims_only_last_binding() {
        let mut l = Ledger::new(PAGE, PAGE);
        l.map_range(0, PAGE, Side::Host).unwrap();
        l.alias(0, PAGE).unwrap();
        l.unmap(0).unwrap();
        assert_eq!(l.snapshot().committed, [PAGE, 0]);
        l.unmap(PAGE).unwrap();
        assert_eq!(l.snapshot().committed, [0, 0]);
        assert_eq!(l.snapshot().physical_pages, 0);
    }
}
