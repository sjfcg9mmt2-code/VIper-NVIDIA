//! Original format-independent readiness rules. Only fence_complete is
//! connected to the native copy worker. Other models are test contracts.
pub(crate) fn fence_complete(completed:u64,expected:u64)->bool {
    expected!=0 && expected!=u64::MAX && completed!=u64::MAX && completed>=expected
}

#[cfg(test)]
mod tests {
    use super::*;
    #[derive(Clone,Copy,Debug,PartialEq,Eq)]
    struct Key { id:u64, generation:u64 }
    #[derive(Clone,Copy)]
    struct Range { start:u64, bytes:u64 }
    impl Range {
        fn end(self)->Option<u64> {
            if self.bytes==0 {None} else {self.start.checked_add(self.bytes)}
        }
        fn overlaps(self,other:Self)->bool {
            match (self.end(),other.end()) {
                (Some(a),Some(b))=>self.start<b && other.start<a,
                _=>true,
            }
        }
    }
    #[derive(Clone,Copy)]
    struct Build { key:Key, fence:u64, source:Range }
    #[derive(Clone,Copy)]
    struct SizeReceipt { key:Key, fence:u64, bytes:u64 }
    // Receipt must identify the exact producer and allocation generation.
    // Live ranges exclude the destination's own allocation.
    fn compact_allowed(build:Build,receipt:SizeReceipt,completed:u64,dst:Range,live:&[Range])->bool {
        build.key==receipt.key && build.key.generation!=0
            && build.fence==receipt.fence && fence_complete(completed,build.fence)
            && receipt.bytes!=0 && receipt.bytes<=build.source.bytes && receipt.bytes<=dst.bytes
            && build.source.start%256==0 && dst.start%256==0
            && build.source.end().is_some() && dst.end().is_some()
            && !build.source.overlaps(dst)
            && live.iter().all(|&r|r.end().is_some() && !r.overlaps(dst))
    }
    #[test]
    fn native_readiness_compaction_generation_and_overlap() {
        let key=Key{id:1,generation:9};
        let build=Build{key,fence:12,source:Range{start:4096,bytes:4096}};
        let receipt=SizeReceipt{key,fence:12,bytes:1024};
        let dst=Range{start:16384,bytes:1024};
        assert!(compact_allowed(build,receipt,12,dst,&[]));
        assert!(!compact_allowed(build,receipt,11,dst,&[]));
        assert!(!compact_allowed(build,receipt,u64::MAX,dst,&[]));
        assert!(!compact_allowed(build,SizeReceipt{key:Key{id:1,generation:8},..receipt},12,dst,&[]));
        assert!(!compact_allowed(build,SizeReceipt{fence:13,..receipt},13,dst,&[]));
        assert!(!compact_allowed(build,receipt,12,Range{bytes:512,..dst},&[]));
        assert!(!compact_allowed(build,receipt,12,Range{start:4096,..dst},&[]));
        assert!(!compact_allowed(build,receipt,12,dst,&[Range{start:16896,bytes:256}]));
        assert!(!compact_allowed(build,receipt,12,Range{start:u64::MAX-255,bytes:1024},&[]));
    }
    #[test]
    fn native_readiness_fence_rejects_device_removed_and_zero() {
        assert!(fence_complete(9,8));
        assert!(fence_complete(8,8));
        assert!(!fence_complete(7,8));
        assert!(!fence_complete(u64::MAX,8));
        assert!(!fence_complete(8,0));
    }
    #[derive(Clone,Copy)]
    struct Part { key:Key, fence:u64 }
    fn ready(key:Key,parts:[Option<Part>;3],done:[u64;3])->bool {
        key.generation!=0 && parts.into_iter().zip(done).all(|(p,f)|
            p.is_some_and(|p|p.key==key && fence_complete(f,p.fence)))
    }
    #[test]
    fn native_readiness_asset_atomic_publication() {
        let k=Key{id:22,generation:2};
        let p=Some(Part{key:k,fence:8});
        assert!(ready(k,[p,p,p],[8,8,8]));
        assert!(!ready(k,[p,p,None],[8,8,8]));
        assert!(!ready(k,[p,p,p],[8,8,7]));
        assert!(!ready(k,[p,p,Some(Part{key:Key{id:22,generation:1},fence:8})],[8,8,8]));
    }
    // Explicit scene requests supplied by a cooperative producer. Visibility
    // and predicted arrival are inputs, not inferred from GPU addresses.
    #[derive(Clone,Copy,Debug,PartialEq,Eq)]
    struct Request {key:Key, visible:bool, deadline:u64, distance:u32, bytes:u64}
    fn schedule(mut input:Vec<Request>,budget:u64,max:usize)->Vec<Request> {
        input.sort_unstable_by_key(|r|(!r.visible,r.deadline,r.distance,r.key.id,r.key.generation));
        let mut left=budget;
        let mut out=Vec::new();
        for r in input {
            if out.len()>=max {break;}
            if r.bytes==0 || r.bytes>left || r.key.generation==0 ||
                out.iter().any(|old:&Request|old.key.id==r.key.id) {continue;}
            left-=r.bytes;out.push(r);
        }
        out
    }
    #[test]
    fn native_readiness_predictive_priority_and_budget() {
        let r=|id,visible,deadline,distance,bytes|Request{key:Key{id,generation:1},visible,deadline,distance,bytes};
        let visible=r(1,true,10,8,32);
        let predicted=r(2,false,2,1,16);
        let distant=r(3,false,4,30,16);
        let too_big=r(4,true,0,1,128);
        assert_eq!(schedule(vec![distant,predicted,too_big,visible,visible],48,4),vec![visible,predicted]);
        assert_eq!(schedule(vec![predicted,visible],48,1),vec![visible]);
        assert!(schedule(vec![too_big],0,4).is_empty());
    }
}
