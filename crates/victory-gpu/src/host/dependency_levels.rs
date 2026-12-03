//! Exact dependency levels for nonempty byte ranges. No GPU or title-specific
//! assumptions. Half-open ranges; (0,0) denotes a read-only operation.
type Range = (usize, usize);
type Access = (Range, Range);

// A segment tree with monotone range-chmax updates. Keep both the local
// lazy tag and subtree maximum; queries account for ancestor tags.
struct MaxTree {
    n: usize,
    tag: Vec<u32>,
    max: Vec<u32>,
}
impl MaxTree {
    fn new(n: usize) -> Self {
        Self { n, tag: vec![0;4*n], max: vec![0;4*n] }
    }
    fn update(&mut self, q: Range, value: u32) {
        self.put(1,0,self.n,q,value);
    }
    fn put(&mut self, i: usize, l: usize, r: usize, q: Range, v: u32) {
        if q.1 <= l || r <= q.0 { return; }
        if q.0 <= l && r <= q.1 {
            self.tag[i]=self.tag[i].max(v);
            self.max[i]=self.max[i].max(v);
            return;
        }
        let m=l+(r-l)/2;
        self.put(2*i,l,m,q,v);
        self.put(2*i+1,m,r,q,v);
        self.max[i]=self.tag[i].max(self.max[2*i]).max(self.max[2*i+1]);
    }
    fn query(&self, q: Range) -> u32 {
        self.get(1,0,self.n,q)
    }
    fn get(&self,i:usize,l:usize,r:usize,q:Range)->u32 {
        if q.1<=l || r<=q.0 { return 0; }
        if q.0<=l && r<=q.1 { return self.max[i]; }
        let m=l+(r-l)/2;
        self.tag[i].max(self.get(2*i,l,m,q)).max(self.get(2*i+1,m,r,q))
    }
}

/// Return None for degenerate ranges, for which the historical overlap
/// predicate is not equivalent to half-open coverage. Caller retains the
/// exact old algorithm for those inputs. Work is O(n log n), O(n) memory.
pub(super) fn levels(accesses: &[Access]) -> Option<Vec<u32>> {
    if accesses.is_empty() { return Some(Vec::new()); }
    if accesses.iter().any(|&(r,w)| r.0>=r.1 || (w!=(0,0) && w.0>=w.1)) {
        return None;
    }
    let mut coords=Vec::with_capacity(accesses.len()*4);
    for &(r,w) in accesses {
        coords.extend([r.0,r.1]);
        if w!=(0,0) { coords.extend([w.0,w.1]); }
    }
    coords.sort_unstable();
    coords.dedup();
    let index=|r:Range| (coords.binary_search(&r.0).unwrap(),coords.binary_search(&r.1).unwrap());
    let mut read=MaxTree::new(coords.len()-1);
    let mut write=MaxTree::new(coords.len()-1);
    let mut out=Vec::with_capacity(accesses.len());
    for &(r,w) in accesses {
        let r=index(r);
        let w=(w!=(0,0)).then(||index(w));
        // Previous level+1, with 0 representing no dependency.
        let mut level=write.query(r);
        if let Some(w)=w {
            level=level.max(write.query(w)).max(read.query(w));
        }
        out.push(level);
        let v=level.checked_add(1)?;
        read.update(r,v);
        if let Some(w)=w { write.update(w,v); }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn reference(a:&[Access])->Vec<u32> {
        let meet=|a:Range,b:Range| a.0<b.1 && b.0<a.1;
        let mut out=Vec::<u32>::new();
        for (i,&(r,w)) in a.iter().enumerate() {
            let mut l=0;
            for (j,&(jr,jw)) in a[..i].iter().enumerate() {
                if (w!=(0,0)||jw!=(0,0)) &&
                    (meet(jw,r)||meet(jw,w)||meet(jr,w)) {
                    l=l.max(out[j]+1);
                }
            }
            out.push(l);
        }
        out
    }
    #[test]
    fn dependency_levels_randomized_oracle() {
        let mut seed=42u64;
        for n in [0,1,17,64,256,1024] {
            for _ in 0..24 {
                let mut a=Vec::new();
                for _ in 0..n {
                    seed=seed.wrapping_mul(6364136223846793005).wrapping_add(1);
                    let start=((seed>>32) as usize)%4096;
                    let len=1+((seed>>20) as usize)%128;
                    let dst=((seed>>8) as usize)%4096;
                    a.push(((start,start+len),if seed&1==0 {(dst,dst+len)} else {(0,0)}));
                }
                assert_eq!(levels(&a),Some(reference(&a)));
            }
        }
    }
    #[test]
    fn dependency_levels_dense_and_disjoint() {
        let dense=vec![((1,9),(1,9));12288];
        assert_eq!(levels(&dense).unwrap(),(0..12288).collect::<Vec<u32>>());
        let disjoint=(0..12288).map(|i|((i*8,i*8+2),(i*8+2,i*8+4))).collect::<Vec<_>>();
        assert!(levels(&disjoint).unwrap().iter().all(|&v|v==0));
        assert_eq!(levels(&[((2,2),(0,0))]),None);
        assert_eq!(levels(&[((1,2),(4,4))]),None);
    }
}
