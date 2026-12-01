//! Stage 4a: exact range planning and generation-scoped mirror accounting.
//! Half-open byte intervals; no page rounding and no assumed residency.
use std::sync::OnceLock;

pub(crate) fn enabled()->bool{
    static ON:OnceLock<bool>=OnceLock::new();
    *ON.get_or_init(||std::env::var_os("VICTORY_V27_SHADOW").is_some_and(|v|v=="1"))
}

// Independent opt-ins. Reuse also requires the shadow identity adapter.
macro_rules! switch {
    ($name:ident,$env:literal)=>{
        pub(crate) fn $name()->bool{
            static ON:OnceLock<bool>=OnceLock::new();
            *ON.get_or_init(||std::env::var_os($env).is_some_and(|v|v=="1"))
        }
    };
}
switch!(reuse_enabled,"VICTORY_V27_REUSE");
switch!(writes_enabled,"VICTORY_V27_WRITES");
switch!(snapshots_enabled,"VICTORY_V27_SNAPSHOTS");
switch!(retire_enabled,"VICTORY_V27_RETIRE_POOL");

// Deliberately limited to the same virtual extent and unchanged map epoch.
// Different virtual addresses still need offset-aware shared writeback.
pub(crate) fn reusable(a:ViewIdentity,b:ViewIdentity,old_epoch:u64,new_epoch:u64,
    width:u64,expected_width:u64,ordinary:bool)->bool{
    ordinary&&old_epoch==new_epoch&&a==b&&a.physical.is_some()&&width==expected_width
}

// Exact ownership declarations stay in the original vector. This union
// is an index for queries only; overlapping flights cannot free each other.
#[derive(Default)]
pub(crate) struct WriteUnion(std::collections::BTreeMap<usize,usize>);
impl WriteUnion{
    pub(crate) fn insert(&mut self,mut a:usize,mut b:usize){
        if a>=b{return;}
        if let Some((&lo,&hi))=self.0.range(..=a).next_back(){
            if hi>=a{a=lo;b=b.max(hi);self.0.remove(&lo);}
        }
        while let Some((&lo,&hi))=self.0.range(a..).next(){
            if lo>b{break;}
            b=b.max(hi);self.0.remove(&lo);
        }
        self.0.insert(a,b);
    }
    pub(crate) fn rebuild(&mut self,ranges:&[(usize,usize)]){
        self.0.clear();
        for &(a,b) in ranges{self.insert(a,b);}
    }
    pub(crate) fn overlaps(&self,a:usize,b:usize)->bool{
        a<b&&self.0.range(..b).next_back().is_some_and(|(_,hi)|*hi>a)
    }
    pub(crate) fn covers(&self,a:usize,b:usize)->bool{
        a==b||(a<b&&self.0.range(..=a).next_back().is_some_and(|(_,hi)|*hi>=b))
    }
    pub(crate) fn gaps(&self,a:usize,b:usize)->Vec<(usize,usize)>{
        if a>=b{return Vec::new();}
        let start=self.0.range(..=a).next_back().map_or(a,|(&lo,_)|lo);
        uncovered((a,b),self.0.range(start..b).map(|(&lo,&hi)|(lo,hi)))
    }
}

switch!(versions_enabled,"VICTORY_V27_VERSIONS");

// Last send number per disjoint byte interval. For stale readback
// protection, only the newest overlapping send matters: a byte is
// protected iff at least one send newer than the fetch covered it.
// This is NOT proof that a GPU shader wrote the byte or that it is current.
#[derive(Default)]
pub(crate) struct VersionedRanges(std::collections::BTreeMap<usize,(usize,u64)>);
impl VersionedRanges{
    fn split(&mut self,at:usize){
        let Some((&lo,&(hi,version)))=self.0.range(..at).next_back() else{return;};
        if at>=hi{return;}
        self.0.insert(lo,(at,version));
        self.0.insert(at,(hi,version));
    }
    pub(crate) fn mark(&mut self,a:usize,b:usize,version:u64){
        if a>=b{return;}
        self.split(a);self.split(b);
        let prior:Vec<_>=self.0.range(a..b).map(|(&lo,&(hi,v))|(lo,hi,v)).collect();
        let mut cursor=a;
        for (lo,hi,v) in prior{
            if cursor<lo{self.0.insert(cursor,(lo,version));}
            if version>v{self.0.insert(lo,(hi,version));}
            cursor=hi;
        }
        if cursor<b{self.0.insert(cursor,(b,version));}
    }
    // Compact equal-version neighbors only after the batch.
    pub(crate) fn compact(&mut self){
        let mut joined=std::collections::BTreeMap::new();
        let mut last=None::<(usize,usize,u64)>;
        for (&lo,&(hi,v)) in &self.0{
            match last{
                Some((a,b,n)) if b==lo&&n==v=>last=Some((a,hi,n)),
                Some((a,b,n))=>{joined.insert(a,(b,n));last=Some((lo,hi,v));},
                None=>last=Some((lo,hi,v)),
            }
        }
        if let Some((a,b,v))=last{joined.insert(a,(b,v));}
        self.0=joined;
    }
    pub(crate) fn forget(&mut self,through:u64){self.0.retain(|_,(_,v)|*v>through);}
    pub(crate) fn near(&self,number:u64,from:usize,to:usize,out:&mut Vec<(usize,usize)>){
        if from>=to{return;}
        let first=self.0.range(..=from).next_back().map_or(from,|(&lo,_)|lo);
        for (&lo,&(hi,v)) in self.0.range(first..to){
            if hi>from&&v>number{out.push((lo.max(from),hi.min(to)));}
        }
    }
    pub(crate) fn len(&self)->usize{self.0.len()}
}

// Tight fit for retired CPU snapshots, not live before-images. Avoid
// assigning a very large retained allocation to a small declaration.
pub(crate) fn snapshot_fit(n:usize)->usize{
    n.saturating_add((n/4).max(64<<10))
}
pub(crate) fn snapshot_budget(headroom:Option<u64>,pressure:bool)->usize{
    if pressure||headroom.is_some_and(|n|n<1536<<20){16<<20}
    else if headroom.is_some_and(|n|n<4<<30){64<<20}
    else{256<<20}
}

// Reservation includes queued and currently executing disposal batches.
// A failed dispatch returns its reservation; it does not wait for the worker.
pub(crate) fn reserve_retired(counter:&std::sync::atomic::AtomicU64,bytes:u64,limit:u64)->bool{
    use std::sync::atomic::Ordering;
    counter.fetch_update(Ordering::AcqRel,Ordering::Acquire,
        |n|n.checked_add(bytes).filter(|&end|end<=limit)).is_ok()
}

// Subtract the union of pending writes from a new snapshot range.
// Never take old bytes again just because another declaration overlaps.
pub(crate) fn uncovered(range:(usize,usize),pending:impl Iterator<Item=(usize,usize)>)->Vec<(usize,usize)>{
    let (lo,hi)=range;
    if lo>=hi{return Vec::new();}
    let mut covered:Vec<_>=pending.map(|(a,b)|(a.max(lo),b.min(hi)))
        .filter(|(a,b)|a<b).collect();
    covered.sort_unstable();
    let mut result=Vec::new();
    let mut cursor=lo;
    for (a,b) in covered{
        if a>cursor{result.push((cursor,a));}
        cursor=cursor.max(b);
        if cursor==hi{break;}
    }
    if cursor<hi{result.push((cursor,hi));}
    result
}

// Counts byte coverage by section generation. Identical offsets from
// distinct section lifetimes are never counted as shared physical bytes.
#[derive(Debug,Default,PartialEq,Eq)]
pub(crate) struct Census{
    pub(crate) mapped_bytes:u64,
    pub(crate) unique_bytes:u64,
}
pub(crate) fn census(mut ranges:Vec<(u64,u64,u64)>)->Census{
    ranges.retain(|&(_,lo,hi)|lo<hi);
    ranges.sort_unstable();
    let mut out=Census::default();
    let mut previous=None;
    let mut end=0;
    for (generation,lo,hi) in ranges{
        out.mapped_bytes=out.mapped_bytes.saturating_add(hi-lo);
        if previous!=Some(generation){previous=Some(generation);end=0;}
        out.unique_bytes=out.unique_bytes.saturating_add(hi.saturating_sub(lo.max(end)));
        end=end.max(hi);
    }
    out
}

// A location key does not grant access or imply current contents. It names
// a contiguous physical interval independently of the virtual address.
#[derive(Clone,Copy,Debug,PartialEq,Eq,Hash,PartialOrd,Ord)]
pub(crate) struct PhysicalRange{
    pub(crate) generation:u64,
    pub(crate) offset:u64,
    pub(crate) len:u64,
}
impl PhysicalRange{
    pub(crate) fn new(generation:u64,offset:u64,len:u64)->Option<Self>{
        if generation==0||len==0{return None;}
        offset.checked_add(len)?;
        Some(Self{generation,offset,len})
    }
    pub(crate) fn contains(self,other:Self)->bool{
        self.generation==other.generation&&self.offset<=other.offset
            &&self.offset+self.len>=other.offset+other.len
    }
}

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub(crate) struct ViewIdentity{
    pub(crate) start:u64,
    pub(crate) len:u64,
    pub(crate) physical:Option<PhysicalRange>,
}
impl ViewIdentity{
    pub(crate) fn classify(self,current:Option<PhysicalRange>)->IdentityState{
        match (self.physical,current){
            (Some(a),Some(b)) if a==b=>IdentityState::Same,
            (Some(_),_)=>IdentityState::Changed,
            (None,Some(_))=>IdentityState::NewlyKnown,
            (None,None)=>IdentityState::Unknown,
        }
    }
}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub(crate) enum IdentityState{Same,Changed,NewlyKnown,Unknown}

// Prototype offset-aware binding: virtual bases need not match. The
// complete requested interval must fit both the view and the backing.
// The caller separately establishes access/version/retirement authority.
pub(crate) fn backing_offset(view:ViewIdentity,backing:PhysicalRange,address:u64,len:u64)->Option<u64>{
    let physical=view.physical?;
    if physical.len!=view.len||len==0{return None;}
    let delta=address.checked_sub(view.start)?;
    if delta.checked_add(len)?>view.len{return None;}
    let requested=PhysicalRange::new(physical.generation,physical.offset.checked_add(delta)?,len)?;
    if !backing.contains(requested){return None;}
    requested.offset.checked_sub(backing.offset)
}

// Separate proof per queue. Missing evidence, failed signals and device
// removal permanently prevent reuse of a submitted lease.
#[derive(Default)]
pub(crate) struct QueueProof{
    required:std::collections::BTreeMap<u64,u64>,
    completed:std::collections::BTreeMap<u64,u64>,
    failed:bool,
    sealed:bool,
}
impl QueueProof{
    pub(crate) fn require(&mut self,queue:u64,value:u64)->bool{
        if self.sealed||value==0||value==u64::MAX{self.failed=true;return false;}
        let v=self.required.entry(queue).or_default();*v=(*v).max(value);true
    }
    pub(crate) fn complete(&mut self,queue:u64,value:u64){
        let v=self.completed.entry(queue).or_default();
        if value==u64::MAX||value<*v{self.failed=true;}else{*v=value;}
    }
    pub(crate) fn seal(&mut self){self.sealed=true;}
    pub(crate) fn retired(&self)->bool{
        self.sealed&&!self.failed&&!self.required.is_empty()&&self.required.iter()
            .all(|(q,v)|self.completed.get(q).is_some_and(|c|c>=v))
    }
}

// Reuse is a later ownership decision, never a consequence of key equality.
// Count only equal physical intervals and equal host resource width/class.
#[derive(Clone,Copy,Debug,PartialEq,Eq,Hash)]
pub(crate) struct CandidateKey{
    pub(crate) physical:PhysicalRange,
    pub(crate) width:u64,
    pub(crate) class:u8,
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn umcl_shadow_coverage_matches_no_gaps(){
        let mut u=WriteUnion::default();
        for (a,b) in [(1,3),(3,9),(12,19),(22,32),(29,40)]{u.insert(a,b);}
        for a in 0..45{for b in a..45{assert_eq!(u.covers(a,b),u.gaps(a,b).is_empty());}}
        assert!(!u.covers(5,4));
    }
    #[test]
    fn umcl_shadow_versioned_ranges_preserve_newest_overlap(){
        let mut v=VersionedRanges::default();
        v.mark(10,30,4);v.mark(20,40,6);v.mark(15,25,3);
        v.compact();assert_eq!(v.len(),2);
        let mut out=Vec::new();v.near(4,0,50,&mut out);
        assert_eq!(out,vec![(20,40)]);
        v.forget(4);out.clear();v.near(0,0,50,&mut out);
        assert_eq!(out,vec![(20,40)]);
    }
    #[test]
    fn umcl_shadow_versioned_ranges_match_history_randomized(){
        let mut seed=18273u64;
        let mut next=||{seed=seed.wrapping_mul(6364136223846793005).wrapping_add(1);(seed>>32) as usize};
        let mut v=VersionedRanges::default();
        let mut reference=[0u64;256];
        let mut retired=0u64;
        for i in 1..=20000u64{
            let a=next()%256;let b=next()%257;
            let lo=a.min(b);let hi=a.max(b);
            let n=retired+1+(next() as u64%32);
            v.mark(lo,hi,n);
            for x in &mut reference[lo..hi]{*x=(*x).max(n);}
            if i%17==0{
                retired+=1;v.forget(retired);
                for x in &mut reference{if *x<=retired{*x=0;}}
            }
            if i%31==0{v.compact();}
            let lo=next()%256;let hi=lo+next()%(257-lo);
            let threshold=retired+next() as u64%32;
            let mut out=Vec::new();v.near(threshold,lo,hi,&mut out);
            let mut actual=[false;256];
            for (a,b) in out{for x in &mut actual[a..b]{assert!(!*x);*x=true;}}
            for x in 0..256{assert_eq!(actual[x],x>=lo&&x<hi&&reference[x]>threshold);}
        }
    }
    #[test]
    #[ignore = "isolated benchmark"]
    fn umcl_shadow_cross_address_benchmark(){
        const SIZE:usize=1<<20;
        const ALIASES:usize=8;
        const ROUNDS:usize=20000;
        let physical=PhysicalRange::new(1,0,SIZE as u64).unwrap();
        let views:Vec<_>=(0..ALIASES).map(|i|ViewIdentity{
            start:(i as u64+1)*(SIZE as u64),len:SIZE as u64,physical:Some(physical)
        }).collect();
        let mut results=Vec::new();
        for canonical in [false,true]{
            let began=std::time::Instant::now();
            let mut copies=vec![vec![0u8;SIZE];if canonical{1}else{ALIASES}];
            let mut checksum=0u64;
            for i in 0..ROUNDS{
                let at=(i*4093)%(SIZE-64);
                let v=views[i%ALIASES];
                let offset=backing_offset(v,physical,v.start+at as u64,64).unwrap() as usize;
                for data in &mut copies{data[offset..offset+64].fill(i as u8);}
                let index=if canonical{0}else{(i+1)%ALIASES};
                checksum+=copies[index][offset..offset+64].iter().map(|&b|b as u64).sum::<u64>();
            }
            assert!(copies.iter().all(|v|v==&copies[0]));
            let final_bytes=copies[0].clone();
            results.push((began.elapsed().as_secs_f64()*1000.,copies.len()*SIZE,checksum,final_bytes));
        }
        assert_eq!(results[0].2,results[1].2);
        assert_eq!(results[0].3,results[1].3);
        println!("BENCH 4G independent_mirror_ms={:.3} canonical_ms={:.3} mirror_bytes={} canonical_bytes={} verified_checksum={}",
            results[0].0,results[1].0,results[0].1,results[1].1,results[0].2);
    }
    #[test]
    #[ignore = "isolated benchmark"]
    fn umcl_shadow_ownership_benchmark(){
        // An explicit simulated fence workload, not a D3D12 GPU benchmark.
        use crate::umcl_v27::{Ledger,Access,Side,Fence,PAGE};
        const ROUNDS:u64=4096;
        let mut ledger=Ledger::new(PAGE,PAGE);
        ledger.map_range(PAGE,PAGE,Side::Host).unwrap();
        ledger.alias(PAGE,2*PAGE).unwrap();
        let mut results=Vec::new();
        for versioned in [false,true]{
            let mut host=vec![0u8;PAGE as usize];
            let mut device=vec![0u8;PAGE as usize];
            let mut copied=PAGE;
            let began=std::time::Instant::now();
            // Explicit initial full synchronization in both arms.
            device.copy_from_slice(&host);
            if versioned{
                let ticket=ledger.plan(PAGE,Access::CopyTo(Side::Device)).unwrap();
                let fence=Fence{queue:2,value:1};
                ledger.submitted(ticket,fence).unwrap();
                ledger.complete(ticket,fence).unwrap();
            }
            for i in 1..=ROUNDS{
                let at=(i as usize*97)%(PAGE as usize-64);
                let alias=if i%2==0{PAGE}else{2*PAGE};
                if versioned{
                    let ticket=ledger.plan(alias,Access::Write(Side::Host)).unwrap();
                    let fence=Fence{queue:1,value:i};
                    host[at..at+64].fill(i as u8);
                    ledger.submitted(ticket,fence).unwrap();
                    ledger.complete(ticket,fence).unwrap();
                    let ticket=ledger.plan(alias,Access::CopyTo(Side::Device)).unwrap();
                    let fence=Fence{queue:2,value:i+1};
                    // The device was fully initialized and synchronized
                    // before the loop; only this proven dirty span changed.
                    // Complete only after the simulated copy.
                    device[at..at+64].copy_from_slice(&host[at..at+64]);copied+=64;
                    ledger.submitted(ticket,fence).unwrap();
                    ledger.complete(ticket,fence).unwrap();
                }else{
                    host[at..at+64].fill(i as u8);
                    device.copy_from_slice(&host);copied+=PAGE;
                }
                assert_eq!(host[at],device[at]);
                std::hint::black_box(&device);
            }
            assert_eq!(host,device);
            results.push((began.elapsed().as_secs_f64()*1000.,copied,device));
        }
        assert_eq!(results[0].2,results[1].2);
        println!("BENCH 4J full_copy_ms={:.3} versioned_dirty_ms={:.3} full_bytes={} dirty_bytes={} verified_rounds={}",
            results[0].0,results[1].0,results[0].1,results[1].1,ROUNDS);
    }
    #[test]
    fn umcl_shadow_cross_address_offset_and_generation(){
        let backing=PhysicalRange::new(7,100,1024).unwrap();
        let view=ViewIdentity{start:0x10000,len:256,physical:PhysicalRange::new(7,200,256)};
        let alias=ViewIdentity{start:0x20000,..view};
        assert_eq!(backing_offset(view,backing,0x10008,16),Some(108));
        assert_eq!(backing_offset(alias,backing,0x20008,16),Some(108));
        assert_eq!(backing_offset(alias,backing,0x200ff,2),None);
        assert_eq!(backing_offset(alias,PhysicalRange::new(8,100,1024).unwrap(),0x20008,16),None);
        assert_eq!(backing_offset(alias,backing,0x1ffff,16),None);
    }
    #[test]
    fn umcl_shadow_queue_proof_requires_all_queues_and_seal(){
        let mut p=QueueProof::default();
        assert!(p.require(1,10));assert!(p.require(2,4));assert!(p.require(1,12));
        p.complete(1,12);p.complete(2,3);
        assert!(!p.retired());p.seal();assert!(!p.retired());
        p.complete(2,4);assert!(p.retired());
        p.complete(1,u64::MAX);assert!(!p.retired());
        let mut p=QueueProof::default();p.seal();assert!(!p.retired());
        assert!(!p.require(1,1));assert!(!p.retired());
    }
    #[test]
    fn umcl_shadow_retired_budget_concurrent_admission(){
        use std::sync::atomic::{AtomicU64,Ordering};
        let held=AtomicU64::new(0);
        std::thread::scope(|scope|{
            for _ in 0..16{
                let held=&held;
                scope.spawn(move||{for _ in 0..16{reserve_retired(held,4,64);}});
            }
        });
        assert_eq!(held.load(Ordering::Acquire),64);
        assert!(!reserve_retired(&held,1,64));
        held.fetch_sub(32,Ordering::AcqRel);
        assert!(reserve_retired(&held,32,64));
        assert!(!reserve_retired(&held,u64::MAX,64));
    }
    #[test]
    fn umcl_shadow_reuse_requires_same_view_epoch_layout(){
        let a=ViewIdentity{start:1000,len:64,physical:PhysicalRange::new(1,0,64)};
        assert!(reusable(a,a,10,10,65536,65536,true));
        assert!(!reusable(a,a,10,11,65536,65536,true));
        assert!(!reusable(a,ViewIdentity{start:2000,..a},10,10,65536,65536,true));
        assert!(!reusable(a,a,10,10,65536,256,true));
        assert!(!reusable(a,a,10,10,65536,65536,false));
        let unknown=ViewIdentity{physical:None,..a};
        assert!(!reusable(unknown,unknown,10,10,65536,65536,true));
    }
    #[test]
    fn umcl_shadow_write_union_preserves_overlap_after_retirement(){
        let mut u=WriteUnion::default();
        u.insert(5,20);u.insert(10,30);u.insert(40,50);
        assert_eq!(u.gaps(0,60),vec![(0,5),(30,40),(50,60)]);
        u.rebuild(&[(10,30),(40,50)]);
        assert!(!u.overlaps(5,10));assert!(u.overlaps(10,11));
        assert_eq!(u.gaps(0,60),vec![(0,10),(30,40),(50,60)]);
    }
    #[test]
    fn umcl_shadow_write_union_randomized(){
        let mut seed=456u64;
        let mut next=||{seed=seed.wrapping_mul(6364136223846793005).wrapping_add(1);(seed>>32) as usize%128};
        for _ in 0..1000{
            let mut u=WriteUnion::default();
            let mut ranges=Vec::new();
            for _ in 0..24{
                let a=next();let b=next();let a0=a.min(b);let b0=a.max(b);
                u.insert(a0,b0);ranges.push((a0,b0));
            }
            let a=next();let b=next();let lo=a.min(b);let hi=a.max(b);
            assert_eq!(u.gaps(lo,hi),uncovered((lo,hi),ranges.iter().copied()));
            assert_eq!(u.overlaps(lo,hi),lo<hi&&ranges.iter().any(|&(a,b)|a<b&&a<hi&&b>lo));
            ranges.truncate(12);u.rebuild(&ranges);
            assert_eq!(u.gaps(lo,hi),uncovered((lo,hi),ranges.iter().copied()));
        }
    }
    #[test]
    fn umcl_shadow_snapshot_limits_are_bounded(){
        assert_eq!(snapshot_fit(1<<20),1280<<10);
        assert_eq!(snapshot_fit(usize::MAX),usize::MAX);
        assert_eq!(snapshot_budget(Some(0),false),16<<20);
        assert_eq!(snapshot_budget(Some(3<<30),false),64<<20);
        assert_eq!(snapshot_budget(Some(8<<30),false),256<<20);
        assert_eq!(snapshot_budget(Some(8<<30),true),16<<20);
    }
    #[test]
    fn umcl_shadow_identity_separates_address_and_generation(){
        let p=PhysicalRange::new(1,100,64).unwrap();
        let a=ViewIdentity{start:1000,len:64,physical:Some(p)};
        let b=ViewIdentity{start:2000,len:64,physical:Some(p)};
        assert_ne!(a,b);
        assert_eq!(a.classify(b.physical),IdentityState::Same);
        assert_eq!(a.classify(PhysicalRange::new(2,100,64)),IdentityState::Changed);
        assert_eq!(a.classify(None),IdentityState::Changed);
        assert_eq!(ViewIdentity{physical:None,..a}.classify(Some(p)),IdentityState::NewlyKnown);
        assert_eq!(ViewIdentity{physical:None,..a}.classify(None),IdentityState::Unknown);
    }
    #[test]
    fn umcl_shadow_physical_range_checked_and_exact(){
        assert!(PhysicalRange::new(0,0,1).is_none());
        assert!(PhysicalRange::new(1,u64::MAX,1).is_none());
        assert!(PhysicalRange::new(1,0,0).is_none());
        let outer=PhysicalRange::new(1,100,64).unwrap();
        assert!(outer.contains(PhysicalRange::new(1,120,44).unwrap()));
        assert!(!outer.contains(PhysicalRange::new(1,120,45).unwrap()));
        assert!(!outer.contains(PhysicalRange::new(2,120,44).unwrap()));
    }
    #[test]
    fn umcl_shadow_candidate_keys_never_mix_layouts_or_generations(){
        let physical=PhysicalRange::new(1,0,100).unwrap();
        let key=CandidateKey{physical,width:256,class:0};
        assert_ne!(key,CandidateKey{width:65536,..key});
        assert_ne!(key,CandidateKey{class:1,..key});
        assert_ne!(key,CandidateKey{physical:PhysicalRange::new(2,0,100).unwrap(),..key});
    }
    #[test]
    fn umcl_shadow_exact_nested_adjacent_and_disjoint(){
        assert_eq!(uncovered((0,100),[(70,90),(10,20),(18,35),(35,40),(12,13),(100,120)].into_iter()),
            vec![(0,10),(40,70),(90,100)]);
        assert!(uncovered((10,20),[(0,30)].into_iter()).is_empty());
        assert!(uncovered((5,5),std::iter::empty()).is_empty());
    }
    #[test]
    fn umcl_shadow_uncovered_matches_byte_reference(){
        let mut seed=123456789u64;
        let mut random=||{seed=seed.wrapping_mul(6364136223846793005).wrapping_add(1);(seed>>32) as usize%257};
        for _ in 0..10000{
            let a=random();let b=random();let lo=a.min(b);let hi=a.max(b);
            let mut pending=Vec::new();
            let mut reference=[false;256];
            for x in lo..hi{reference[x]=true;}
            for _ in 0..32{
                let a=random();let b=random();let a0=a.min(b);let b0=a.max(b);
                pending.push((a0,b0));
                for x in a0..b0{reference[x]=false;}
            }
            let actual=uncovered((lo,hi),pending.into_iter());
            let mut mask=[false;256];
            for (a,b) in actual{for x in a..b{assert!(!mask[x]);mask[x]=true;}}
            assert_eq!(mask,reference);
        }
    }
    #[test]
    fn umcl_shadow_census_generation_and_exact_overlap(){
        let result=census(vec![(1,0,100),(1,30,80),(1,100,120),(2,0,100),(1,115,130)]);
        assert_eq!(result,Census{mapped_bytes:285,unique_bytes:230});
    }
    #[test]
    fn umcl_shadow_census_empty_and_disjoint(){
        assert_eq!(census(vec![(1,10,10),(1,20,10)]),Census::default());
        assert_eq!(census(vec![(1,1,3),(1,4,6)]),Census{mapped_bytes:4,unique_bytes:4});
    }
}
