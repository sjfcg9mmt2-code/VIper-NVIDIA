//! Stage 3d: conservative direct-queue retirement proof tracking.
//! Diagnostic only: raw shader addresses can reach any published slot.
//! A recording remains a possible reader until discarded/reset, even after
//! its last submission completes. No frame-age or submitted-fence shortcuts.
use std::sync::{Mutex,OnceLock};

#[derive(Default,Debug)]
struct Tracker {
    recordings:u64,
    required:u64,
    completed:u64,
    failed:bool,
}
impl Tracker {
    fn begin(&mut self){match self.recordings.checked_add(1){
        Some(n)=>self.recordings=n,None=>self.failed=true,
    }}
    fn end(&mut self){match self.recordings.checked_sub(1){
        Some(n)=>self.recordings=n,None=>self.failed=true,
    }}
    fn signal(&mut self,value:u64,success:bool){
        if !success||value==0||value==u64::MAX||value<self.required {
            self.failed=true;return;
        }
        self.required=value;
    }
    fn sample(&mut self,value:u64){
        if value==u64::MAX||value<self.completed{self.failed=true;return;}
        self.completed=value;
    }
    fn quiescent(&self)->bool{
        !self.failed&&self.recordings==0&&self.completed>=self.required
    }
}

static TRACKER:Mutex<Tracker>=Mutex::new(Tracker{recordings:0,required:0,completed:0,failed:false});
fn tracker()->std::sync::MutexGuard<'static,Tracker>{
    TRACKER.lock().unwrap_or_else(|e|e.into_inner())
}
fn enabled()->bool{
    static ENABLED:OnceLock<bool>=OnceLock::new();
    *ENABLED.get_or_init(||std::env::var_os("VICTORY_V27_OBSERVE").is_some_and(|v|v=="1"))
}
// Owned by the recording's Deferred state. Its destructor cannot grant
// reclamation, because a signalled submission may still be executing.
pub(crate) struct Recording;
impl Recording{
    pub(crate) fn start()->Option<Self>{
        if !enabled(){return None;}
        tracker().begin();Some(Self)
    }
}
impl Drop for Recording{
    fn drop(&mut self){tracker().end();}
}
pub(crate) fn signal(value:u64,success:bool){
    if enabled(){tracker().signal(value,success);}
}
pub(crate) fn sample(value:u64){
    if !enabled(){return;}
    let mut t=tracker();
    t.sample(value);
    static SAMPLES:std::sync::atomic::AtomicU64=std::sync::atomic::AtomicU64::new(0);
    let n=SAMPLES.fetch_add(1,std::sync::atomic::Ordering::Relaxed)+1;
    if n.is_power_of_two()||n%256==0{
        tracing::info!(recordings=t.recordings,required=t.required,completed=t.completed,
            failed=t.failed,direct_quiescent=t.quiescent(),
            "V27 retirement proof probe (no recycling)");
    }
}
pub(crate) fn requested()->bool{enabled()}

// This gate is deliberately independent of allocation and has no authority
// to release a slot. Every flag must be established under the final runtime
// synchronization contract before it can be used for real reuse.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Evidence {
    pub(crate) recordings_retired:bool,
    pub(crate) direct_retired:bool,
    pub(crate) directory_upload_retired:bool,
    pub(crate) arena_upload_retired:bool,
    pub(crate) arena_writer_retired:bool,
    pub(crate) other_consumers_proven:bool,
    pub(crate) healthy:bool,
}
impl Evidence {
    pub(crate) fn blockers(self)->u8 {
        u8::from(!self.recordings_retired)
        | (u8::from(!self.direct_retired)<<1)
        | (u8::from(!self.directory_upload_retired)<<2)
        | (u8::from(!self.arena_upload_retired)<<3)
        | (u8::from(!self.arena_writer_retired)<<4)
        | (u8::from(!self.other_consumers_proven)<<5)
        | (u8::from(!self.healthy)<<6)
    }
    pub(crate) fn eligible(self)->bool { self.blockers()==0 }
}
pub(crate) fn evidence(directory:(u64,u64), upload:(u64,u64), writer:(u64,u64))->Evidence {
    if !enabled(){return Evidence::default();}
    let t=tracker();
    Evidence{
        recordings_retired:t.recordings==0,
        direct_retired:t.required!=0 && t.completed>=t.required,
        directory_upload_retired:directory.1>=directory.0,
        arena_upload_retired:upload.1>=upload.0,
        arena_writer_retired:writer.1>=writer.0,
        // No live proof yet for copy queue, CPU landing and snapshots.
        other_consumers_proven:false,
        healthy:!t.failed,
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn umcl_v27_retirement_unsubmitted_and_resubmitted_recordings(){
        let mut t=Tracker::default();
        assert!(t.quiescent());t.begin();assert!(!t.quiescent());
        t.signal(4,true);t.sample(4);assert!(!t.quiescent());
        t.signal(5,true);t.end();assert!(!t.quiescent());
        t.sample(5);assert!(t.quiescent());
    }
    #[test]
    fn umcl_v27_retirement_multiple_recordings_and_discard(){
        let mut t=Tracker::default();t.begin();t.begin();t.end();
        t.signal(9,true);t.sample(9);assert!(!t.quiescent());
        t.end();assert!(t.quiescent());
    }
    #[test]
    fn umcl_v27_retirement_failed_signal_and_device_removal(){
        for removed in [false,true]{
            let mut t=Tracker::default();t.begin();
            if removed{t.signal(1,true);t.sample(u64::MAX);}
            else{t.signal(1,false);t.sample(1);}
            t.end();assert!(!t.quiescent());assert!(t.failed);
        }
    }
    #[test]
    fn umcl_v27_reclamation_requires_every_independent_proof(){
        for mask in 0..128u8 {
            let e=Evidence{
                recordings_retired:mask&1!=0,direct_retired:mask&2!=0,
                directory_upload_retired:mask&4!=0,arena_upload_retired:mask&8!=0,
                arena_writer_retired:mask&16!=0,other_consumers_proven:mask&32!=0,
                healthy:mask&64!=0,
            };
            assert_eq!(e.blockers(),127^mask);
            assert_eq!(e.eligible(),mask==127);
        }
    }
    #[test]
    fn umcl_v27_reclamation_defaults_fail_closed(){
        assert_eq!(Evidence::default().blockers(),127);
        assert!(!Evidence::default().eligible());
    }
    #[test]
    fn umcl_v27_retirement_regression_is_sticky(){
        let mut t=Tracker::default();t.signal(10,true);t.sample(10);
        assert!(t.quiescent());t.sample(9);t.sample(11);
        assert!(!t.quiescent());assert!(t.failed);
    }
}
