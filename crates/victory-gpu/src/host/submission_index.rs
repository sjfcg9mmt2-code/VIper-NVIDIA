//! Exact generic interval and stable execution-order helpers.
//! No ownership inference or synchronization elision.
type Range=(usize,usize);

// Input invariant: sorted, disjoint, nonadjacent, nonempty intervals.
// Preserve adjacency joining and the existing empty-range behavior.
pub(super) fn insert_range(ranges:&mut Vec<Range>,mut r:Range){
    if r.0>=r.1 {return;}
    let first=ranges.partition_point(|v|v.1<r.0);
    let mut end=first;
    while end<ranges.len() && ranges[end].0<=r.1 {
        r.0=r.0.min(ranges[end].0);
        r.1=r.1.max(ranges[end].1);
        end+=1;
    }
    if first==end {ranges.insert(first,r);}
    else {
        ranges[first]=r;
        ranges.drain(first+1..end);
    }
}

// Counting sort of operation indexes by level, retaining original order.
// Preserve empty levels, because the recorder still visits them.
pub(super) struct Buckets { offsets:Vec<usize>, indices:Vec<usize> }
impl Buckets {
    pub(super) fn new(levels:impl IntoIterator<Item=u32>,max:u32)->Option<Self>{
        let levels:Vec<_>=levels.into_iter().map(|v|v as usize).collect();
        let n=max as usize;
        // In the real planner the maximum is bounded by MOST. Reject
        // unexpectedly sparse or malformed input rather than overallocate.
        if n>levels.len().max(1) || levels.iter().any(|&v|v>n){return None;}
        let mut offsets=vec![0usize;n+2];
        for &v in &levels{offsets[v+1]+=1;}
        for i in 1..offsets.len(){offsets[i]+=offsets[i-1];}
        let mut next=offsets.clone();
        let mut indices=vec![0;levels.len()];
        for (i,v) in levels.into_iter().enumerate(){
            indices[next[v]]=i;next[v]+=1;
        }
        Some(Self{offsets,indices})
    }
    pub(super) fn at(&self,level:u32)->&[usize]{
        let l=level as usize;
        &self.indices[self.offsets[l]..self.offsets[l+1]]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn reference(ranges:&mut Vec<Range>,r:Range){
        if r.0<r.1 {ranges.push(r);}
        ranges.sort_unstable();
        let mut out:Vec<Range>=Vec::new();
        for &(a,b) in ranges.iter(){
            match out.last_mut(){
                Some(last) if a<=last.1=>last.1=last.1.max(b),
                _=>out.push((a,b)),
            }
        }
        *ranges=out;
    }
    #[test]
    fn submission_index_ranges_match_every_prefix(){
        let mut seed=9u64;
        for n in [0,1,16,256,4096]{
            let(mut old,mut new)=(Vec::new(),Vec::new());
            for _ in 0..n{
                seed=seed.wrapping_mul(6364136223846793005).wrapping_add(1);
                let a=((seed>>32) as usize)%65536;
                let b=a+((seed>>16) as usize)%64;
                reference(&mut old,(a,b));insert_range(&mut new,(a,b));
                assert_eq!(old,new);
            }
        }
        let mut r=vec![(1,2),(3,4),(5,6)];
        insert_range(&mut r,(2,5));assert_eq!(r,vec![(1,6)]);
        insert_range(&mut r,(usize::MAX-1,usize::MAX));assert_eq!(r.len(),2);
    }
    #[test]
    fn submission_index_stable_buckets_match_scan(){
        let mut seed=87u64;
        for n in [0usize,1,16,256,4096,12288]{
            let levels:Vec<u32>=(0..n).map(|_|{
                seed=seed.wrapping_mul(6364136223846793005).wrapping_add(1);
                ((seed>>32) as usize%n.max(1)) as u32
            }).collect();
            let max=levels.iter().copied().max().unwrap_or(0);
            let b=Buckets::new(levels.iter().copied(),max).unwrap();
            for l in 0..=max{
                let old:Vec<_>=levels.iter().enumerate().filter_map(|(i,&v)|(v==l).then_some(i)).collect();
                assert_eq!(b.at(l),old);
            }
        }
        assert!(Buckets::new([0,4],4).is_none());
    }
}
