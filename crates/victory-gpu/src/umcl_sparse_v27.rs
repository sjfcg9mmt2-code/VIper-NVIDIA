//! Stable-address, demand-committed CPU before-images. Not GPU backing.
//! The parent Shadow owns lifetime; never decommit while a worker may use
//! raw addresses. Only committed pages covering captured ranges are touched.
use std::sync::atomic::{AtomicU64,Ordering};
use windows_sys::Win32::System::Memory::{VirtualAlloc,VirtualFree,MEM_RESERVE,MEM_COMMIT,MEM_RELEASE,PAGE_NOACCESS,PAGE_READWRITE};
const PAGE:usize=4096;
static RESERVED:AtomicU64=AtomicU64::new(0);
static COMMITTED:AtomicU64=AtomicU64::new(0);
static CREATED:AtomicU64=AtomicU64::new(0);
static COMMIT_CALLS:AtomicU64=AtomicU64::new(0);
static COMMIT_US:AtomicU64=AtomicU64::new(0);
static FALLBACK:AtomicU64=AtomicU64::new(0);

pub(crate) fn enabled()->bool{
    static ON:std::sync::OnceLock<bool>=std::sync::OnceLock::new();
    *ON.get_or_init(||std::env::var_os("VICTORY_V27_SPARSE").is_some_and(|v|v=="1"))
}
pub(crate) fn counters()->[u64;6]{
    [&RESERVED,&COMMITTED,&CREATED,&COMMIT_CALLS,&COMMIT_US,&FALLBACK].map(|v|v.load(Ordering::Relaxed))
}

pub(crate) struct Sparse {
    base:usize,
    bytes:usize,
    committed:crate::umcl_shadow_v27::WriteUnion,
    committed_bytes:usize,
}
impl Sparse{
    pub(crate) fn reserve(bytes:usize)->Option<Self>{
        let bytes=bytes.checked_add(PAGE-1)?&!(PAGE-1);
        if bytes==0{return None;}
        // SAFETY: private address reservation, inaccessible until committed.
        let base=unsafe{VirtualAlloc(std::ptr::null(),bytes,MEM_RESERVE,PAGE_NOACCESS)} as usize;
        if base==0{FALLBACK.fetch_add(1,Ordering::Relaxed);return None;}
        RESERVED.fetch_add(bytes as u64,Ordering::Relaxed);
        CREATED.fetch_add(1,Ordering::Relaxed);
        Some(Self{base,bytes,committed:Default::default(),committed_bytes:0})
    }
    // All allocations keep their original address. If commitment fails,
    // fail explicitly rather than moving a snapshot under queued raw pointers.
    pub(crate) fn ensure(&mut self,lo:usize,hi:usize){
        assert!(lo<=hi&&hi<=self.bytes,"V27 snapshot range outside reservation");
        if self.committed.covers(lo,hi){return;}
        let a=lo&!(PAGE-1);
        let b=hi.checked_add(PAGE-1).expect("snapshot round overflow")&!(PAGE-1);
        for (from,to) in self.committed.gaps(a,b){
            let began=std::time::Instant::now();
            // SAFETY: page-aligned subrange of this owned reservation.
            let p=unsafe{VirtualAlloc((self.base+from) as _,to-from,MEM_COMMIT,PAGE_READWRITE)};
            if p as usize!=self.base+from{
                tracing::error!(from,to,"V27 sparse snapshot commitment failed; cannot relocate live snapshot");
                std::process::abort();
            }
            self.committed.insert(from,to);
            self.committed_bytes+=to-from;
            COMMITTED.fetch_add((to-from) as u64,Ordering::Relaxed);
            COMMIT_CALLS.fetch_add(1,Ordering::Relaxed);
            COMMIT_US.fetch_add(began.elapsed().as_micros() as u64,Ordering::Relaxed);
        }
    }
    pub(crate) fn contains(&self,lo:usize,hi:usize)->bool{
        lo<=hi&&hi<=self.bytes&&self.committed.covers(lo,hi)
    }
    pub(crate) fn as_ptr(&self)->*const u8{self.base as *const u8}
    pub(crate) fn as_mut_ptr(&mut self)->*mut u8{self.base as *mut u8}
}
impl Drop for Sparse{
    fn drop(&mut self){
        // SAFETY: unique reservation, parent no longer has live consumers.
        let ok=unsafe{VirtualFree(self.base as _,0,MEM_RELEASE)};
        if ok!=0{
            RESERVED.fetch_sub(self.bytes as u64,Ordering::Relaxed);
            COMMITTED.fetch_sub(self.committed_bytes as u64,Ordering::Relaxed);
        }else{tracing::error!("V27 sparse snapshot release failed");}
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    #[ignore = "isolated benchmark"]
    fn umcl_sparse_benchmark(){
        const SIZE:usize=64<<20;
        const ROUNDS:usize=32;
        const SPANS:usize=128;
        let mut results=Vec::new();
        for sparse in [false,true]{
            let start=std::time::Instant::now();
            let mut sum=0u64;
            let mut committed=0usize;
            for r in 0..ROUNDS{
                let mut s=Sparse::reserve(SIZE).expect("reserve");
                if !sparse{s.ensure(0,SIZE);}
                for i in 0..SPANS{
                    let at=((i*127+r*31)%(SIZE/PAGE))*PAGE;
                    s.ensure(at,at+PAGE);
                    // SAFETY: this page is committed. Same bytes in each case.
                    let page=unsafe{std::slice::from_raw_parts_mut(s.as_mut_ptr().add(at),PAGE)};
                    page.fill((i+r) as u8);
                    sum+=page.iter().map(|&b|b as u64).sum::<u64>();
                }
                committed+=s.committed_bytes;
                std::hint::black_box(s.as_ptr());
            }
            results.push((start.elapsed().as_secs_f64()*1000.,committed,sum));
        }
        assert_eq!(results[0].2,results[1].2);
        println!("BENCH 4H dense_commit_ms={:.3} sparse_commit_ms={:.3} dense_committed_bytes={} sparse_committed_bytes={} verified_checksum={}",
            results[0].0,results[1].0,results[0].1,results[1].1,results[0].2);
    }
    #[test]
    fn umcl_sparse_stable_address_and_partial_commit(){
        let mut s=Sparse::reserve(64<<20).expect("reserve");
        let p=s.as_mut_ptr();
        s.ensure(17,33);
        s.ensure((32<<20)+9,(32<<20)+13);
        assert_eq!(s.committed_bytes,2*PAGE);
        assert!(s.contains(17,33));
        assert!(!s.contains(0,2*PAGE));
        // SAFETY: these exact bytes have been committed.
        unsafe{p.add(17).write(81);p.add((32<<20)+9).write(29);}
        s.ensure(0,2*PAGE);
        assert_eq!(s.committed_bytes,3*PAGE);
        assert_eq!(p,s.as_mut_ptr());
        // SAFETY: same committed bytes, no decommit occurred.
        unsafe{assert_eq!(p.add(17).read(),81);assert_eq!(p.add((32<<20)+9).read(),29);}
    }
    #[test]
    fn umcl_sparse_commit_covers_cross_page_ranges(){
        let mut s=Sparse::reserve(16*PAGE).unwrap();
        s.ensure(PAGE-2,PAGE+2);
        s.ensure(PAGE+1,3*PAGE+1);
        assert_eq!(s.committed_bytes,4*PAGE);
        assert!(s.contains(PAGE-2,3*PAGE+1));
        assert!(!s.contains(4*PAGE,5*PAGE));
    }
}
