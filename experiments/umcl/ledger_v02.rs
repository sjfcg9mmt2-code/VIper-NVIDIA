//! UMCL v0.2 reference model. Serialized transactions, simulated queues.
//! No D3D12 device access. Each physical page has one canonical byte store.
use std::collections::{BTreeMap, BTreeSet, VecDeque};
pub const PAGE:u64=65536;
pub const LIMIT:u64=1<<40;
#[derive(Debug,Clone,Copy,PartialEq,Eq)]
pub enum Error { Alignment, Bounds, Conflict, Missing, Busy, Budget, Fence, Overflow }
#[derive(Debug,Clone,Copy,PartialEq,Eq,PartialOrd,Ord)]
pub struct Ticket { pub queue:usize, pub value:u64 }
#[derive(Default)]
struct Physical { refs:u32, bytes:Option<Box<[u8]>>, readers:BTreeSet<Ticket>, writer:Option<Ticket> }
struct Job { ticket:Ticket, reads:BTreeSet<u64>, writes:Vec<(u64,usize,Vec<u8>)>, pages:BTreeSet<u64> }
pub struct Memory {
    maps:BTreeMap<u64,u64>, physical:BTreeMap<u64,Physical>,
    queues:[VecDeque<Job>;3], submitted:[u64;3], completed:[u64;3],
    max_pages:usize, max_backed:usize, backed:usize,
}
impl Memory {
    pub fn new(max_pages:usize,max_backed:usize)->Self {
        Self{maps:BTreeMap::new(),physical:BTreeMap::new(),queues:std::array::from_fn(|_|VecDeque::new()),submitted:[0;3],completed:[0;3],max_pages,max_backed,backed:0}
    }
    fn range(start:u64,len:u64)->Result<std::ops::Range<u64>,Error>{
        if len==0 || start%PAGE!=0 || len%PAGE!=0{return Err(Error::Alignment);}
        let end=start.checked_add(len).ok_or(Error::Overflow)?;
        if end>LIMIT{return Err(Error::Bounds);} Ok(start/PAGE..end/PAGE)
    }
    pub fn map(&mut self,va:u64,pa:u64,len:u64)->Result<(),Error>{
        let v=Self::range(va,len)?;let p=Self::range(pa,len)?;
        if v.clone().any(|i|self.maps.contains_key(&i)){return Err(Error::Conflict);}
        let new=p.clone().filter(|i|!self.physical.contains_key(i)).count();
        if new>self.max_pages.saturating_sub(self.physical.len()){return Err(Error::Budget);}
        for (i,j) in v.zip(p){self.maps.insert(i,j);self.physical.entry(j).or_default().refs+=1;} Ok(())
    }
    pub fn unmap(&mut self,va:u64,len:u64)->Result<(),Error>{
        let r=Self::range(va,len)?;
        for i in r.clone(){let p=self.maps.get(&i).ok_or(Error::Missing)?;let s=&self.physical[p];if s.writer.is_some()||!s.readers.is_empty(){return Err(Error::Busy);}}
        for i in r{let p=self.maps.remove(&i).unwrap();let s=self.physical.get_mut(&p).unwrap();s.refs-=1;
            if s.refs==0{if s.bytes.is_some(){self.backed-=1;}self.physical.remove(&p);}
        } Ok(())
    }
    fn spans(&self,addr:u64,len:usize)->Result<Vec<(u64,usize,usize)>,Error>{
        let end=addr.checked_add(len as u64).ok_or(Error::Overflow)?;
        if end>LIMIT || addr>=LIMIT{return Err(Error::Bounds);}
        let mut out=Vec::new();let mut at=addr;
        while at<end{let off=(at%PAGE) as usize;let n=((PAGE-off as u64).min(end-at)) as usize;
            let p=*self.maps.get(&(at/PAGE)).ok_or(Error::Missing)?;out.push((p,off,n));at+=n as u64;
        } Ok(out)
    }
    fn budget(&self,pages:&BTreeSet<u64>)->Result<(),Error>{
        let n=pages.iter().filter(|p|self.physical[p].bytes.is_none()).count();
        if n>self.max_backed.saturating_sub(self.backed){Err(Error::Budget)}else{Ok(())}
    }
    fn ensure(&mut self,pages:&BTreeSet<u64>){
        for p in pages{let s=self.physical.get_mut(p).unwrap();if s.bytes.is_none(){s.bytes=Some(vec![0;PAGE as usize].into_boxed_slice());self.backed+=1;}}
    }
    pub fn read(&self,addr:u64,len:usize)->Result<Vec<u8>,Error>{
        let spans=self.spans(addr,len)?;
        if spans.iter().any(|(p,_,_)|self.physical[p].writer.is_some()){return Err(Error::Busy);}
        let mut out=Vec::with_capacity(len);
        for (p,o,n) in spans{if let Some(b)=&self.physical[&p].bytes{out.extend_from_slice(&b[o..o+n]);}else{out.resize(out.len()+n,0);}}Ok(out)
    }
    pub fn write(&mut self,addr:u64,data:&[u8])->Result<(),Error>{
        let spans=self.spans(addr,data.len())?;
        let pages:BTreeSet<_>=spans.iter().map(|s|s.0).collect();
        if pages.iter().any(|p|{let s=&self.physical[p];s.writer.is_some()||!s.readers.is_empty()}){return Err(Error::Busy);}
        self.budget(&pages)?;self.ensure(&pages);
        let mut i=0;for (p,o,n) in spans{self.physical.get_mut(&p).unwrap().bytes.as_mut().unwrap()[o..o+n].copy_from_slice(&data[i..i+n]);i+=n;}Ok(())
    }
    // Readers hold leases; writers exclusively reserve physical pages. Conflicts
    // are rejected, not queued behind implicit waits. Completion is per queue.
    pub fn submit(&mut self,q:usize,reads:&[(u64,usize)],writes:&[(u64,&[u8])])->Result<Ticket,Error>{
        if q>=3{return Err(Error::Fence);}
        let t=Ticket{queue:q,value:self.submitted[q].checked_add(1).ok_or(Error::Overflow)?};
        let mut rp=BTreeSet::new();let mut wp=BTreeSet::new();let mut patches=Vec::new();
        for &(a,n) in reads{for (p,_,_) in self.spans(a,n)?{rp.insert(p);}}
        for &(a,data) in writes{let mut i=0;for (p,o,n) in self.spans(a,data.len())?{wp.insert(p);patches.push((p,o,data[i..i+n].to_vec()));i+=n;}}
        if rp.iter().any(|p|self.physical[p].writer.is_some()) || wp.iter().any(|p|{let s=&self.physical[p];s.writer.is_some()||!s.readers.is_empty()}){return Err(Error::Busy);}
        self.budget(&wp)?;self.ensure(&wp);
        for p in &rp{self.physical.get_mut(p).unwrap().readers.insert(t);}
        for p in &wp{self.physical.get_mut(p).unwrap().writer=Some(t);}
        self.submitted[q]=t.value;self.queues[q].push_back(Job{ticket:t,reads:rp,writes:patches,pages:wp});Ok(t)
    }
    pub fn complete(&mut self,t:Ticket)->Result<(),Error>{
        let q=t.queue;
        if q>=3 || t.value<=self.completed[q] || t.value>self.submitted[q]{return Err(Error::Fence);}
        while self.queues[q].front().is_some_and(|j|j.ticket.value<=t.value){
            let j=self.queues[q].pop_front().unwrap();
            for (p,o,b) in j.writes{self.physical.get_mut(&p).unwrap().bytes.as_mut().unwrap()[o..o+b.len()].copy_from_slice(&b);}
            for p in j.reads{self.physical.get_mut(&p).unwrap().readers.remove(&j.ticket);}
            for p in j.pages{self.physical.get_mut(&p).unwrap().writer=None;}
        }self.completed[q]=t.value;Ok(())
    }
    pub fn counts(&self)->(usize,usize,usize){(self.maps.len(),self.physical.len(),self.backed)}
}
#[cfg(test)]
mod tests {
use super::*;
use std::sync::{Arc,Mutex,Barrier};
fn rng(s:&mut u64)->u64{*s^=*s<<13;*s^=*s>>7;*s^=*s<<17;*s}
#[test] fn cross_page_alias_and_atomic_failure(){
 let mut m=Memory::new(4,2);m.map(0,0,2*PAGE).unwrap();m.map(4*PAGE,0,2*PAGE).unwrap();
 m.write(PAGE-2,&[1,2,3,4]).unwrap();assert_eq!(m.read(5*PAGE-2,4).unwrap(),[1,2,3,4]);
 assert_eq!(m.write(2*PAGE-1,&[7,8]),Err(Error::Missing));assert_eq!(m.read(2*PAGE-1,1).unwrap(),[0]);
 m.map(8*PAGE,8*PAGE,PAGE).unwrap();assert_eq!(m.write(8*PAGE,&[9]),Err(Error::Budget));
 m.unmap(0,2*PAGE).unwrap();assert_eq!(m.counts(),(3,3,2));
 m.unmap(4*PAGE,2*PAGE).unwrap();assert_eq!(m.counts(),(1,1,0));m.write(8*PAGE,&[9]).unwrap();
}
#[test] fn independent_queues_and_reader_leases(){
 let mut m=Memory::new(4,4);m.map(0,0,3*PAGE).unwrap();m.map(4*PAGE,0,PAGE).unwrap();
 let a=m.submit(0,&[(0,1)],&[]).unwrap();let b=m.submit(1,&[(4*PAGE,1)],&[]).unwrap();
 let c=m.submit(2,&[],&[(PAGE,&[42])]).unwrap();
 assert_eq!(m.read(PAGE,1),Err(Error::Busy));assert_eq!(m.write(0,&[1]),Err(Error::Busy));
 m.complete(c).unwrap();assert_eq!(m.read(PAGE,1).unwrap(),[42]);m.complete(b).unwrap();
 assert_eq!(m.unmap(4*PAGE,PAGE),Err(Error::Busy));m.complete(a).unwrap();m.write(0,&[1]).unwrap();
 assert_eq!(m.complete(a),Err(Error::Fence));
 let d=m.submit(0,&[],&[(2*PAGE,&[3])]).unwrap();let e=m.submit(0,&[],&[(PAGE,&[4])]).unwrap();
 m.complete(e).unwrap();assert_eq!(m.read(2*PAGE,1).unwrap(),[3]);assert_eq!(m.complete(d),Err(Error::Fence));
}
#[test] fn sparse_16_gib_metadata(){
 let n=262144usize;let mut m=Memory::new(n,2);
 m.map(0,0,n as u64*PAGE).unwrap();m.map(LIMIT-PAGE,0,PAGE).unwrap();
 assert_eq!(m.counts(),(n+1,n,0));m.write(LIMIT-1,&[19]).unwrap();assert_eq!(m.read(PAGE-1,1).unwrap(),[19]);
 assert_eq!(m.map(LIMIT-2*PAGE,n as u64*PAGE,PAGE),Err(Error::Budget));
 m.unmap(0,n as u64*PAGE).unwrap();assert_eq!(m.counts(),(1,1,1));m.unmap(LIMIT-PAGE,PAGE).unwrap();assert_eq!(m.counts(),(0,0,0));
}
fn random_run(iter:u64,seed:u64){
 let mut m=Memory::new(16,16);m.map(0,0,16*PAGE).unwrap();m.map(32*PAGE,0,16*PAGE).unwrap();
 let mut model=vec![0u8;16*PAGE as usize];let mut s=seed;
 for i in 0..iter{
  let p=(rng(&mut s) as usize)%(model.len()-32);let a=p as u64;let b=a+32*PAGE;
  let data=rng(&mut s).to_le_bytes();let q=(rng(&mut s)%3) as usize;
  match rng(&mut s)%5{
   0=>{m.write(a,&data).unwrap();model[p..p+8].copy_from_slice(&data);}
   1=>{let t=m.submit(q,&[],&[(b,&data)]).unwrap();assert_eq!(m.read(a,8),Err(Error::Busy));m.complete(t).unwrap();model[p..p+8].copy_from_slice(&data);}
   2=>{assert_eq!(m.read(b,8).unwrap(),model[p..p+8]);}
   3=>{let t=m.submit(q,&[(a,8)],&[]).unwrap();assert_eq!(m.write(b,&data),Err(Error::Busy));m.complete(t).unwrap();}
   _=>{let page=b/PAGE*PAGE;m.unmap(page,PAGE).unwrap();assert_eq!(m.read(page,1),Err(Error::Missing));m.map(page,page-32*PAGE,PAGE).unwrap();}
  }
  if i%100_000==0{assert_eq!(m.read(0,model.len()).unwrap(),model);}
 }
 assert_eq!(m.read(0,model.len()).unwrap(),model);
}
#[test] fn randomized_byte_oracle(){random_run(1_000_000,0x123456789abcdef);}
#[test] fn sixteen_contending_threads(){
 let m=Arc::new(Mutex::new(Memory::new(16,16)));m.lock().unwrap().map(0,0,16*PAGE).unwrap();
 let barrier=Arc::new(Barrier::new(16));
 let threads:Vec<_>=(0..16).map(|id|{let m=m.clone();let b=barrier.clone();std::thread::spawn(move||{
 b.wait();for i in 0..10000u64{let mut g=m.lock().unwrap();let a=id*PAGE;
 g.write(a,&i.to_le_bytes()).unwrap();assert_eq!(g.read(a,8).unwrap(),i.to_le_bytes());}
 })}).collect();
 for t in threads{t.join().unwrap();}
 let g=m.lock().unwrap();for id in 0..16{assert_eq!(g.read(id*PAGE,8).unwrap(),9999u64.to_le_bytes());}
}
#[test] #[ignore] fn ten_million(){random_run(10_000_000,0x987654321abc);}
#[test] #[ignore] fn endurance(){
 let start=std::time::Instant::now();let mut seed=1234567;let mut batches=0u64;
 while start.elapsed()<std::time::Duration::from_secs(1800){random_run(100_000,rng(&mut seed));batches+=1;}
 eprintln!("endurance batches: {batches}, operations: {}",batches*100_000);
}
}
