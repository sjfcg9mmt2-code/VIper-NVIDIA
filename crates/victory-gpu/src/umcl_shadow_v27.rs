//! Stage 4a: exact range planning and generation-scoped mirror accounting.
//! Half-open byte intervals; no page rounding and no assumed residency.
use std::sync::OnceLock;

pub(crate) fn enabled()->bool{
    static ON:OnceLock<bool>=OnceLock::new();
    *ON.get_or_init(||std::env::var_os("VICTORY_V27_SHADOW").is_some_and(|v|v=="1"))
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

#[cfg(test)]
mod tests{
    use super::*;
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
