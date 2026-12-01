//! What goes up to copies in the card's memory goes up as it was when its
//! submission was prepared (`VICTORY_SEND_OWN`, on by default; `0`: as
//! before).
//!
//! The sends were copies out of the copies' CPU sides, which the card makes
//! when it comes to the submission. By then later submissions are prepared
//! (two frames of them with `VICTORY_RELAY`), and their refreshes have
//! written the same CPU sides: the earlier submission's shaders then read a
//! later one's bytes. For what the title's CPU writes that is as on the
//! console (it does not write what the card still reads). But the title's
//! own buffer copies are commands in its lists, and those are done by us
//! when a submission is prepared: "a value to a buffer, a draw that reads
//! it" in one submission and the same with another value in the next is
//! ordinary, and both draws read the second value.
//!
//! So each submission's bytes are taken out of the CPU sides into memory of
//! the submission's own when they are taken from the dirty lists, and the
//! card copies them from there. Runs of a few words, which a refresh that
//! sends only what changed makes many of, go as pairs of offset and value,
//! stored by one dispatch per copy; the others as a copy each.

use super::*;
use crate::shadow::Shadow;

pub(super) fn own() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VICTORY_SEND_OWN").is_none_or(|v| v != "0"))
}

/// Runs up to this many bytes go as pairs.
const SHORT: usize = 256;

/// Whether a run of `len` bytes at offset `at` of a copy goes as pairs.
fn short(at: usize, len: usize) -> bool {
    len <= SHORT && at % 4 == 0 && len % 4 == 0
}

/// Whether a run of `len` bytes at offset `at` of a copy in the card's memory
/// is no copy command of its own, but pairs of one dispatch.
pub(crate) fn goes_as_words(at: usize, len: usize) -> bool {
    own() && short(at, len)
}

/// Whether the title's bytes that go in under flights' writes
/// (`Shadow::merge_under_writes`) go in by whole words
/// (`VICTORY_UNDER_WORDS=0`: by the bytes that changed, as before).
///
/// By bytes nearly every run (a float's three low bytes) was a copy command
/// of its own, and a submission with more than 4,096 of them stood until the
/// flights had landed: 4 to 14 ms of a steady frame (session play-1125-0203:
/// "more changed runs than a submission sends up"), for some 20 KB. Whole
/// words are pairs of one dispatch, and are not counted.
///
/// A word is taken to be the title's or the shaders', not shared: where the
/// title changed a byte of a word of which a flight's shader writes another
/// byte, that byte is as it was before the flight. The landing rests on the
/// same ([`crate::shadow::exact_back`]).
pub(crate) fn words_under() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| own() && std::env::var_os("VICTORY_UNDER_WORDS").is_none_or(|v| v != "0"))
}

const SCATTER: &str = r#"
#define RS "RootConstants(num32BitConstants=2, b0), SRV(t0), UAV(u0)"
cbuffer Part : register(b0) { uint at; uint count; };
ByteAddressBuffer pairs : register(t0);
RWByteAddressBuffer card : register(u0);
[RootSignature(RS)]
[numthreads(64, 1, 1)]
void main(uint3 id : SV_DispatchThreadID) {
    if (id.x >= count) return;
    uint2 p = pairs.Load2(at + id.x * 8u);
    card.Store(p.x, p.y);
}
"#;

struct Pass {
    root: ID3D12RootSignature,
    pso: ID3D12PipelineState,
}

fn pass(host: &Host) -> Option<&'static Pass> {
    static PASS: OnceLock<Option<Pass>> = OnceLock::new();
    PASS.get_or_init(|| {
        let code = compile(SCATTER, windows::core::s!("main"), windows::core::s!("cs_5_1")).ok()?;
        // SAFETY: the code lives through the calls; the root signature is
        // inside it.
        unsafe {
            let root: ID3D12RootSignature = host.device.CreateRootSignature(0, &code).ok()?;
            let pso: ID3D12PipelineState = host
                .device
                .CreateComputePipelineState(&D3D12_COMPUTE_PIPELINE_STATE_DESC {
                    pRootSignature: std::mem::transmute_copy(&root),
                    CS: D3D12_SHADER_BYTECODE {
                        pShaderBytecode: code.as_ptr().cast(),
                        BytecodeLength: code.len(),
                    },
                    ..Default::default()
                })
                .ok()?;
            name(&pso, || "victory: changed words sent to the card".into());
            Some(Pass { root, pso })
        }
    })
    .as_ref()
}

/// Memory a submission's sends come from, mapped.
pub(super) struct Memory {
    buffer: ID3D12Resource,
    data: usize,
    size: u64,
    migration: Option<Migration>,
    graphics_fence: Option<u64>,
}

// The private submission snapshot has no guest aliases and is immutable
// after preparation. Copy only this snapshot, never a live shadow buffer.
// All objects remain owned by CardPlan until the graphics fence retires it.
struct Migration {
    local: ID3D12Resource,
    allocator: ID3D12CommandAllocator,
    list: ID3D12GraphicsCommandList,
    fence: ID3D12Fence,
    value: u64,
    capacity: u64,
    _reservation: MigrationReservation,
}

// The singleton host owns the device; these objects are free-threaded.
// A slot is exclusively owned by a submission or the retired pool.
unsafe impl Send for Migration {}

const MIGRATION_SLOTS: u64 = 2;
fn v27_gpu_pool()->bool{
    static ON:OnceLock<bool>=OnceLock::new();
    *ON.get_or_init(||std::env::var_os("VICTORY_V27_GPU_POOL").is_some_and(|v|v=="1"))
}
static V27_POOL:[std::sync::atomic::AtomicU64;6]=[const{std::sync::atomic::AtomicU64::new(0)};6];
// Private upload buffers may be sized more closely to actual use. The
// existing committed-resource allocator remains the fallback.
fn v27_upload_capacity(size:u64)->Option<u64>{
    size.max(256<<10).checked_next_power_of_two()
}
fn v27_fence_pass(required:Option<u64>,completed:u64)->bool{
    required.is_some_and(|v|v!=0&&v!=u64::MAX&&completed!=u64::MAX&&completed>=v)
}
impl Memory{
    pub(super) fn stamp_graphics(&mut self,value:Option<u64>){
        if v27_gpu_pool(){self.graphics_fence=value;}
    }
}
#[test]
fn umcl_v27_pool_capacity_and_fence(){
    assert_eq!(v27_upload_capacity(1),Some(256<<10));
    assert_eq!(v27_upload_capacity((1<<20)+1),Some(2<<20));
    assert_eq!(v27_upload_capacity(u64::MAX),None);
    assert!(!v27_fence_pass(None,10));
    assert!(!v27_fence_pass(Some(10),9));
    assert!(!v27_fence_pass(Some(10),u64::MAX));
    assert!(!v27_fence_pass(Some(0),10));
    assert!(v27_fence_pass(Some(10),10));
}
static MIGRATION_LIVE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static MIGRATION_SPARE: Mutex<Vec<Migration>> = Mutex::new(Vec::new());

struct MigrationReservation;
impl MigrationReservation {
    fn take() -> Option<Self> {
        MIGRATION_LIVE.fetch_update(Ordering::AcqRel, Ordering::Acquire, |n|
            (n < MIGRATION_SLOTS).then_some(n + 1)).ok()?;
        Some(Self)
    }
}
impl Drop for MigrationReservation {
    fn drop(&mut self) {
        MIGRATION_LIVE.fetch_sub(1, Ordering::AcqRel);
    }
}

fn migration_enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VICTORY_V24_ASYNC_MIGRATION").is_some_and(|v| v == "1"))
}

fn migration_admit(bytes: u64, budget: u64, used: u64) -> bool {
    (8 << 20..=128 << 20).contains(&bytes)
        && used.checked_add(bytes).is_some_and(|end| end <= budget.saturating_sub((budget / 10).max(512 << 20)))
}

fn migration_capacity(bytes: u64) -> Option<u64> {
    (8 << 20..=128 << 20).contains(&bytes).then(|| bytes.next_power_of_two())
}

fn migration_pressure() -> bool {
    if crate::asked_for!("VICTORY_V25_MIGRATION") {
        // Keep the emergency floor. Moderate pressure may reuse a
        // retired allocation but may not grow the migration pool.
        return crate::residency::critical_commit()
            || crate::residency::headroom().is_none_or(|n| n < 1536 << 20);
    }
    crate::residency::pressured()
        || crate::residency::headroom().is_some_and(|n| n < 1536 << 20)
}

fn migration_stat(counter: &std::sync::atomic::AtomicU64, reason: &'static str, bytes: u64) {
    let count = counter.fetch_add(1, Ordering::Relaxed) + 1;
    if count.is_power_of_two() {
        tracing::info!(count, bytes, reason, slots = MIGRATION_LIVE.load(Ordering::Acquire),
            "V24 snapshot migration");
    }
}

static MIGRATION_NEW: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static MIGRATION_REUSED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static MIGRATION_FALLBACK: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn migrate(host: &Host, source: &ID3D12Resource, bytes: u64) -> Option<Migration> {
    if !migration_enabled() || on_card() { return None; }
    // Trim cached local resources even if this snapshot is too small to
    // migrate. Under pressure no new migration is started.
    if migration_pressure() {
        MIGRATION_SPARE.lock().unwrap_or_else(|e| e.into_inner()).clear();
        migration_stat(&MIGRATION_FALLBACK, "system pressure", bytes);
        return None;
    }
    let capacity = migration_capacity(bytes)?;
    let mut pool = MIGRATION_SPARE.lock().unwrap_or_else(|e| e.into_inner());
    let [budget, used, ..] = host.video_memory()?;
    let reuse = pool.iter().enumerate().filter(|(_, m)| m.capacity >= capacity)
        .min_by_key(|(_, m)| m.capacity).map(|(i, _)| i);
    // Existing capacity is already included in reported usage. Never
    // charge its full allocation twice, but preserve the local reserve.
    let v25 = crate::asked_for!("VICTORY_V25_MIGRATION");
    if v25 && crate::residency::pressured() && reuse.is_none() {
        migration_stat(&MIGRATION_FALLBACK, "V25 growth blocked by pressure", bytes);
        return None;
    }
    // Deliberately conservative for reused slots too. Budget samples may lag;
    // the two-slot hard limit bounds all live and cached local allocations.
    let admitted = if v25 && reuse.is_some() {
        used.saturating_add(128 << 20) <= budget.saturating_sub((budget / 10).max(512 << 20))
    } else { migration_admit(capacity, budget, used.saturating_add(128 << 20)) };
    if !admitted {
        pool.clear();
        migration_stat(&MIGRATION_FALLBACK, "local budget", bytes);
        return None;
    }
    static QUEUE: OnceLock<Option<ID3D12CommandQueue>> = OnceLock::new();
    // SAFETY: a retired slot has passed its graphics completion fence,
    // which is ordered behind its copy fence. No active slot enters the pool.
    unsafe {
        let queue = QUEUE.get_or_init(|| host.device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC {
            Type: D3D12_COMMAND_LIST_TYPE_COPY, ..Default::default()
        }).ok()).as_ref()?;
        let fit = reuse;
        let (mut slot, reused) = if let Some(i) = fit {
            let m = pool.swap_remove(i);
            m.allocator.Reset().ok()?;
            m.list.Reset(&m.allocator, None).ok()?;
            (m, true)
        } else {
            // Remove undersized retired slots before trying to reserve a new one.
            pool.clear();
            let Some(reservation) = MigrationReservation::take() else {
                migration_stat(&MIGRATION_FALLBACK, "slots busy", bytes);
                return None;
            };
            let local = host.uav_buffer(capacity)?;
            let allocator: ID3D12CommandAllocator = host.device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_COPY).ok()?;
            let list: ID3D12GraphicsCommandList = host.device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_COPY, &allocator, None).ok()?;
            let fence: ID3D12Fence = host.device.CreateFence(0, D3D12_FENCE_FLAG_NONE).ok()?;
            (Migration { local, allocator, list, fence, value: 0, capacity, _reservation: reservation }, false)
        };
        drop(pool);
        slot.value = slot.value.checked_add(1)?;
        // Copy the used snapshot extent, not the rounded allocation capacity.
        // Both queues use buffer COMMON promotion/decay; the consumer reads only.
        slot.list.CopyBufferRegion(&slot.local, 0, source, 0, bytes);
        slot.list.Close().ok()?;
        let command: ID3D12CommandList = slot.list.cast().ok()?;
        queue.ExecuteCommandLists(&[Some(command)]);
        // No fallback after ExecuteCommandLists: the source and slot are in use.
        if let Err(e) = queue.Signal(&slot.fence, slot.value) {
            // Even a custom failure reporter that unwinds must not release
            // resources named by the already submitted copy command.
            std::mem::forget(source.clone());
            std::mem::forget(slot);
            fail(format_args!("V24 snapshot migration signal failed: {e}"));
        }
        migration_stat(if reused { &MIGRATION_REUSED } else { &MIGRATION_NEW },
            if reused { "reused" } else { "allocated" }, bytes);
        Some(slot)
    }
}

// SAFETY: a D3D12 object (free-threaded) and its mapping, with one owner.
unsafe impl Send for Memory {}

impl Drop for Memory {
    fn drop(&mut self) {
        // give_back takes the slot only after the graphics fence retires.
        // An unexpected early drop has no such proof. Retain both resources
        // rather than freeing memory that either GPU queue may still use.
        // This is an abnormal-path bounded leak, not a normal pool return.
        if let Some(slot) = self.migration.take() {
            std::mem::forget(self.buffer.clone());
            std::mem::forget(slot);
            tracing::error!("V24 snapshot dropped without retirement; GPU resources retained");
        }
    }
}

/// What submissions that have run gave back.
static SPARE: Mutex<Vec<Memory>> = Mutex::new(Vec::new());

/// At most this much is kept (of the card's memory, with [`on_card`]).
fn kept() -> u64 {
    let normal = if on_card() { 256 << 20 } else { 768 << 20 };
    if v27_gpu_pool(){
        return v25_spare_limit(normal.min(256<<20),crate::residency::headroom(),crate::residency::pressured());
    }
    static V24: OnceLock<bool> = OnceLock::new();
    let enabled = *V24.get_or_init(|| std::env::var_os("VICTORY_V24_MEMORY_PRESSURE").is_some_and(|v| v == "1"));
    if crate::asked_for!("VICTORY_V25_MEMORY") {
        return v25_spare_limit(normal, crate::residency::headroom(), crate::residency::pressured());
    }
    spare_limit(normal, crate::residency::headroom(), enabled)
}

fn v25_spare_limit(normal: u64, headroom: Option<u64>, pressure: bool) -> u64 {
    match headroom {
        Some(n) if n < 1536 << 20 => normal.min(64 << 20),
        Some(n) if n < 4 << 30 || pressure => normal.min(256 << 20),
        _ if pressure => normal.min(256 << 20),
        _ => normal,
    }
}

fn v25_trim_spare(spare: &mut Vec<Memory>, limit: u64) -> Vec<Memory> {
    spare.sort_by_key(|m| std::cmp::Reverse(m.size));
    let mut total = spare.iter().map(|m| m.size).sum::<u64>();
    let mut gone = Vec::new();
    while total > limit && !spare.is_empty() {
        let m = spare.remove(0);
        total -= m.size;
        gone.push(m);
    }
    gone
}

pub(super) fn trim_idle() {
    if !crate::asked_for!("VICTORY_V25_MEMORY")&&!v27_gpu_pool() { return; }
    let gone = {
        let mut spare = SPARE.lock().unwrap_or_else(|e| e.into_inner());
        v25_trim_spare(&mut spare, kept())
    };
    if !gone.is_empty() {
        let bytes = gone.iter().map(|m| m.size).sum::<u64>();
        tracing::info!(bytes, "V25 retired submission upload buffers trimmed");
    }
    drop(gone);
    if migration_pressure() {
        let gone = std::mem::take(&mut *MIGRATION_SPARE.lock().unwrap_or_else(|e| e.into_inner()));
        drop(gone);
    }
}

#[cfg(test)]
#[test]
fn v25_upload_spare_limits_preserve_emergency_floor() {
    let normal = 768 << 20;
    assert_eq!(v25_spare_limit(normal, Some(0), true), 64 << 20);
    assert_eq!(v25_spare_limit(normal, Some(3 << 30), true), 256 << 20);
    assert_eq!(v25_spare_limit(normal, Some(8 << 30), false), normal);
}

fn spare_limit(normal: u64, headroom: Option<u64>, enabled: bool) -> u64 {
    if enabled && headroom.is_some_and(|n| n < 1536 << 20) {
        normal.min(128 << 20)
    } else { normal }
}

/// Whether the memory lies in the card's memory, written by the CPU through
/// the bus (`VICTORY_SEND_BAR=1`): the copies on the card's drawing queue, which
/// nothing overlaps, then cross no bus. In a captured frame they took 5.4 ms of
/// the card's 30 (342 copies), and take 0.4 this way; but filling it takes the
/// submitting thread 8-9 ms a frame instead of 3 (73-93 MB, run card-3 against
/// card-1), so it is a loss while the card waits for that thread: off by
/// default.
fn on_card() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VICTORY_SEND_BAR").is_some_and(|v| v == "1"))
}

fn memory(host: &Host, size: u64) -> Option<Memory> {
    {
        let mut spare = SPARE.lock().unwrap_or_else(|e| e.into_inner());
        let fit = spare.iter().enumerate().filter(|(_, m)| m.size >= size).min_by_key(|(_, m)| m.size).map(|(i, _)| i);
        if let Some(i) = fit {
            let mut m=spare.swap_remove(i);
            m.graphics_fence=None;
            if v27_gpu_pool(){
                V27_POOL[0].fetch_add(1,Ordering::Relaxed);
                V27_POOL[1].fetch_add(m.size,Ordering::Relaxed);
            }
            return Some(m);
        }
    }
    // By doubles, so that the next of about this size finds it: what
    // submissions send differs from frame to frame.
    let size = if v27_gpu_pool(){v27_upload_capacity(size)?}else{size.max(8 << 20).next_power_of_two()};
    let began=std::time::Instant::now();
    let mapped = if on_card() { host.mapped_card_buffer(size, false) } else { None };
    let (buffer, data) = match mapped {
        Some(made) => made,
        None => host.upload_buffer(size)?,
    };
    name(&buffer, || "bytes a submission sends up".into());
    if v27_gpu_pool(){
        V27_POOL[2].fetch_add(1,Ordering::Relaxed);
        V27_POOL[3].fetch_add(began.elapsed().as_nanos() as u64,Ordering::Relaxed);
    }
    Some(Memory {
        buffer,
        data: data as usize,
        size,
        migration: None,
        graphics_fence: None,
    })
}

/// The submission has run.
pub(super) fn give_back(host:&Host,mut memory: Memory) {
    if v27_gpu_pool(){
        // The existing card_done path guarantees CPU readback/landing
        // completion. Independently require actual completion of the
        // graphics fence stamped on this submission and its copy fence.
        let direct=unsafe{host.fence.GetCompletedValue()};
        let copy_ok=memory.migration.as_ref().is_none_or(|slot|
            v27_fence_pass(Some(slot.value),unsafe{slot.fence.GetCompletedValue()}));
        if !v27_fence_pass(memory.graphics_fence,direct)||!copy_ok{
            V27_POOL[5].fetch_add(1,Ordering::Relaxed);
            tracing::error!(required=?memory.graphics_fence,direct,copy_ok,
                "V27 private upload pool retirement proof failed");
            // Do not reuse or release GPU-visible storage after failed proof.
            std::mem::forget(memory);
            fail(format_args!("V27 private upload retirement proof failed"));
        }
        V27_POOL[4].fetch_add(1,Ordering::Relaxed);
        memory.graphics_fence=None;
    }
    // Graphics completion implies copy completion (the queue waited on it).
    if let Some(slot) = memory.migration.take() {
        let mut pool = MIGRATION_SPARE.lock().unwrap_or_else(|e| e.into_inner());
        if migration_pressure() {
            pool.clear();
        } else {
            pool.push(slot);
        }
    }
    let mut spare = SPARE.lock().unwrap_or_else(|e| e.into_inner());
    spare.push(memory);
    if crate::asked_for!("VICTORY_V25_MEMORY")||v27_gpu_pool() {
        let gone = v25_trim_spare(&mut spare, kept());
        drop(spare);
        drop(gone);
        return;
    }
    spare.sort_by_key(|m| std::cmp::Reverse(m.size));
    while spare.iter().map(|m| m.size).sum::<u64>() > kept() {
        spare.remove(0);
    }
}

/// Since the last frame-rate line: bytes copied, runs copied, words stored,
/// microseconds of taking them out of the CPU sides.
pub(super) static STATS: [std::sync::atomic::AtomicU64; 4] = [const { std::sync::atomic::AtomicU64::new(0) }; 4];

/// One copy's sends: ranges copied (offset in the copy, in the memory,
/// bytes), and its pairs (where in the memory, how many).
struct Copy {
    runs: Vec<(usize, u64, usize)>,
    pairs: (u64, u32),
}

/// Where a submission's bytes are taken to.
pub(super) struct Own {
    memory: Memory,
    copies: Vec<Copy>,
}

/// Runs whose pairs are one piece of work.
const RUNS_AT_A_TIME: usize = 4096;

// Byte prefix offsets are relative to the snapshot's pair section.
// Empty chunks do not occupy space; workers never overlap.
fn pair_chunks<'a>(ranges: &'a [(usize, usize)], mut emit: impl FnMut(&'a [(usize, usize)], usize)) -> usize {
    let mut words = 0;
    for chunk in ranges.chunks(RUNS_AT_A_TIME) {
        let n = chunk.iter().filter(|&&(a,b)| short(a,b-a)).map(|&(a,b)| (b-a)/4).sum::<usize>();
        if n != 0 {
            emit(chunk, words * 8);
            words += n;
        }
    }
    words
}

#[cfg(test)]
#[test]
fn v24_dirty_plan_pair_chunks_match_reference() {
    let mut ranges = Vec::new();
    for i in 0..(RUNS_AT_A_TIME * 3 + 11) {
        let a = i * 1024 + usize::from(i % 7 == 0);
        let n = if i / RUNS_AT_A_TIME == 1 { 512 } else { [0,4,16,256,260,512][i % 6] };
        ranges.push((a, a+n));
    }
    let mut prefix = 0;
    let words = pair_chunks(&ranges, |chunk, offset| {
        assert_eq!(offset, prefix * 8);
        prefix += chunk.iter().filter(|&&(a,b)| short(a,b-a)).map(|&(a,b)| (b-a)/4).sum::<usize>();
    });
    let expected = ranges.iter().filter(|&&(a,b)| short(a,b-a)).map(|&(a,b)| (b-a)/4).sum::<usize>();
    assert_eq!(words, expected);
    assert_eq!(prefix, expected);
    assert_eq!(pair_chunks(&[], |_,_| panic!("empty work")), 0);
}

static V21_OVERLAP_ROUNDS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

static V25_SEND: [std::sync::atomic::AtomicU64; 4] = [const { std::sync::atomic::AtomicU64::new(0) }; 4];

pub(super) fn v25_log(frames: f64) {
    if v27_gpu_pool(){
        let [reused,reused_capacity,allocated,allocation_ns,retired,proof_failures]=
            V27_POOL.each_ref().map(|n|n.swap(0,Ordering::Relaxed));
        tracing::info!(reused,reused_capacity,allocated,allocation_ns,retired,proof_failures,
            "V27 private GPU upload pool (since last frame report)");
    }
    if !crate::asked_for!("VICTORY_V25_UPLOAD") { return; }
    let [before,after,ready,waited] = V25_SEND.each_ref().map(|n|n.swap(0,Ordering::Relaxed));
    tracing::info!(bulk_regions_per_frame=before as f64/frames, bulk_commands_per_frame=after as f64/frames,
        migration_ready=ready, migration_waited=waited, "V25 upload commands and completed migration waits");
}

// Coalesce only a contiguous source and destination within one shadow.
// No padding bytes, unwritten bytes or other resources are introduced.
fn contiguous_uploads(runs: &[(usize,u64,usize)], mut emit: impl FnMut(usize,u64,usize)) -> usize {
    let mut i = 0;
    let mut count = 0;
    while i < runs.len() {
        let (dst,src,mut n) = runs[i];
        i += 1;
        while let Some(&(d,s,len)) = runs.get(i) {
            if dst.checked_add(n) != Some(d) || src.checked_add(n as u64) != Some(s) { break; }
            let Some(joined) = n.checked_add(len) else { break; };
            n = joined;
            i += 1;
        }
        emit(dst,src,n);
        count += 1;
    }
    count
}

#[cfg(test)]
#[test]
fn v25_upload_coalescing_preserves_exact_bytes_and_padding() {
    let runs = [(0,0,16),(16,16,16),(32,48,16),(48,64,16),(80,80,16),(96,80,16)];
    let mut out = Vec::new();
    assert_eq!(contiguous_uploads(&runs, |d,s,n|out.push((d,s,n))),4);
    assert_eq!(out,[(0,0,32),(32,48,32),(80,80,16),(96,80,16)]);
    assert_eq!(contiguous_uploads(&[], |_,_,_|panic!("empty")),0);
}

pub(super) fn v21_overlap_rounds() -> u64 {
    V21_OVERLAP_ROUNDS.swap(0, Ordering::Relaxed)
}

fn upload_chunks(moves: &[(usize, usize, usize)]) -> Vec<(usize, usize, usize)> {
    const CHUNK: usize = 256 << 10;
    let mut out = Vec::new();
    for &(src, dst, len) in moves {
        let mut at = 0;
        while at < len {
            let n = (len - at).min(CHUNK);
            out.push((src + at, dst + at, n));
            at += n;
        }
    }
    out
}

#[cfg(test)]
#[test]
fn v21_upload_chunks_preserve_every_byte_and_boundary() {
    let input = [(11, 100, 0), (7, 1000, 17), (100, 1 << 20, (1 << 20) + 7)];
    let chunks = upload_chunks(&input);
    assert_eq!(chunks.iter().map(|c| c.2).sum::<usize>(), input.iter().map(|c| c.2).sum());
    for &(src, dst, len) in &input {
        let mut at = 0;
        for &(a, b, n) in chunks.iter().filter(|c| c.1 >= dst && c.1 < dst + len) {
            assert_eq!((a, b), (src + at, dst + at));
            assert!(n > 0 && n <= 256 << 10);
            at += n;
        }
        assert_eq!(at, len);
    }
}

// Only reuse immutable bulk snapshot bytes. Two shadows of the same guest
// page can hold different versions, so physical identity alone is never
// sufficient. Keep writable shadow resources and every GPU copy separate.
const CANONICAL_COMPARE_BUDGET: usize = 8 << 20;
const CANONICAL_LOOKUPS: usize = 128;

fn canonical_snapshot_enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VICTORY_V24_CANONICAL_SNAPSHOT").is_some_and(|v| v == "1"))
}

fn v27_alias_upload()->bool{
    static ON:OnceLock<bool>=OnceLock::new();
    *ON.get_or_init(||std::env::var_os("VICTORY_V27_ALIAS_UPLOAD").is_some_and(|v|v=="1"))
}
static V27_ALIAS:[std::sync::atomic::AtomicU64;4]=[const{std::sync::atomic::AtomicU64::new(0)};4];
type CanonicalKey = (u64, u64, usize);

// An immutable upload payload can be shared across virtual aliases even
// when the destination resources must remain independent. Keep alignment
// and full range containment explicit; no extrapolation across gaps.
fn v27_contained(old:CanonicalKey,new:CanonicalKey)->Option<usize>{
    if old.0!=new.0||new.2==0{return None;}
    let delta=usize::try_from(new.1.checked_sub(old.1)?).ok()?;
    if delta%16!=0||delta.checked_add(new.2)?>old.2{return None;}
    Some(delta)
}
#[test]
fn umcl_v27_upload_containment(){
    assert_eq!(v27_contained((1,100,128),(1,116,32)),Some(16));
    assert_eq!(v27_contained((1,100,128),(2,116,32)),None);
    assert_eq!(v27_contained((1,100,128),(1,115,32)),None);
    assert_eq!(v27_contained((1,100,128),(1,212,32)),None);
    assert_eq!(v27_contained((1,100,128),(1,99,1)),None);
}

struct SnapshotAliases {
    candidates: std::collections::BTreeMap<CanonicalKey, Vec<(usize, u64)>>,
    lookups: usize,
    remaining: usize,
    saved: u64,
    multiple: bool,
    contained: bool,
}

impl SnapshotAliases {
    fn new() -> Self {
        let mut this=Self::with_versions(crate::asked_for!("VICTORY_V26_SNAPSHOT")||v27_alias_upload());
        this.contained=v27_alias_upload();
        this
    }

    fn with_versions(multiple: bool) -> Self {
        Self { candidates: Default::default(), lookups: CANONICAL_LOOKUPS,
            remaining: CANONICAL_COMPARE_BUDGET, saved: 0, multiple, contained: false }
    }

    // SAFETY: both source ranges are initialized and held stable for the
    // same duration as the ordinary snapshot preparation copies.
    unsafe fn reuse(&mut self, key: CanonicalKey, source: usize, next: u64) -> Option<u64> {
        let n = key.2;
        if self.contained {
            let began=std::time::Instant::now();
            // At most CANONICAL_LOOKUPS keys can have been added in this
            // submission. Only compare containing ranges of the same generation.
            let mut hit=None;
            'search: for (&old,versions) in self.candidates.range((key.0,0,0)..=(key.0,key.1,usize::MAX)).rev(){
                if old==key{continue;}
                let Some(delta)=v27_contained(old,key) else{continue;};
                for &(ptr,offset) in versions{
                    if n>self.remaining{break 'search;}
                    self.remaining-=n;
                    V27_ALIAS[1].fetch_add(n as u64,Ordering::Relaxed);
                    // SAFETY: both initialized stable source ranges; delta+n
                    // is inside the previously planned immutable payload.
                    if unsafe{std::slice::from_raw_parts((ptr+delta) as *const u8,n)
                        ==std::slice::from_raw_parts(source as *const u8,n)}{
                        hit=offset.checked_add(delta as u64);
                        break 'search;
                    }
                }
            }
            V27_ALIAS[3].fetch_add(began.elapsed().as_nanos() as u64,Ordering::Relaxed);
            if let Some(offset)=hit{
                self.saved+=n as u64;
                V27_ALIAS[0].fetch_add(n as u64,Ordering::Relaxed);
                V27_ALIAS[2].fetch_add(1,Ordering::Relaxed);
                return Some(offset);
            }
        }
        let versions = self.candidates.entry(key).or_default();
        for &(old, offset) in versions.iter() {
            if n > self.remaining { return None; }
            self.remaining -= n;
            let equal = unsafe {
                std::slice::from_raw_parts(old as *const u8, n)
                    == std::slice::from_raw_parts(source as *const u8, n)
            };
            if equal {
                self.saved += n as u64;
                return Some(offset);
            }
        }
        // A different byte version of a physical range is not equivalent.
        // Keep a bounded number of already-planned immutable snapshots so
        // a later alias can match the correct version, not just the first.
        let limit = if self.multiple { 4 } else { 1 };
        if versions.len() < limit { versions.push((source, next)); }
        None
    }
}



#[test]
fn umcl_v27_upload_reuse_requires_equal_subrange(){
    let a=[3u8;128];
    let b=[3u8;32];
    let c=[4u8;32];
    let mut cache=SnapshotAliases::with_versions(true);
    cache.contained=true;
    unsafe{
        assert_eq!(cache.reuse((1,0,128),a.as_ptr() as usize,0),None);
        assert_eq!(cache.reuse((1,16,32),b.as_ptr() as usize,128),Some(16));
        assert_eq!(cache.reuse((1,16,32),c.as_ptr() as usize,128),None);
        assert_eq!(cache.reuse((2,16,32),b.as_ptr() as usize,160),None);
    }
    assert_eq!(cache.saved,32);
}
#[cfg(test)]
#[test]
fn v26_snapshot_versions_require_exact_bytes_and_keep_compare_budget() {
    let a = [1u8; 32];
    let b = [2u8; 32];
    let c = [3u8; 32];
    let key = (7, 0, a.len());
    let mut legacy = SnapshotAliases::with_versions(false);
    let mut current = SnapshotAliases::with_versions(true);
    for cache in [&mut legacy, &mut current] {
        unsafe {
            assert_eq!(cache.reuse(key, a.as_ptr() as usize, 0), None);
            assert_eq!(cache.reuse(key, b.as_ptr() as usize, 32), None);
        }
    }
    unsafe {
        assert_eq!(legacy.reuse(key, b.as_ptr() as usize, 64), None);
        assert_eq!(current.reuse(key, b.as_ptr() as usize, 64), Some(32));
        assert_eq!(current.reuse(key, a.as_ptr() as usize, 96), Some(0));
        assert_eq!(current.reuse(key, c.as_ptr() as usize, 128), None);
        assert_eq!(current.reuse((8, 0, 32), a.as_ptr() as usize, 160), None);
        current.remaining = 31;
        assert_eq!(current.reuse(key, a.as_ptr() as usize, 192), None);
    }
    assert_eq!(current.saved, 64);
    assert_eq!(current.remaining, 31);
}

/// Takes what `dirty` sends up out of the CPU sides.
pub(super) fn take(host: &Host, dirty: &[(std::sync::Arc<Shadow>, Vec<(usize, usize)>)]) -> Option<Own> {
    let began = std::time::Instant::now();
    pass(host)?;
    // Runs of whole words of the copy: only those are pairs. (A byte beside
    // them in a word may be the card's.)
    let short = |&(a, b): &(usize, usize)| short(a, b - a);
    let mut at = 0u64;
    let mut copies = Vec::with_capacity(dirty.len());
    let mut moves: Vec<(usize, usize, usize)> = Vec::new();
    let mut aliases = (canonical_snapshot_enabled()||v27_alias_upload()).then(SnapshotAliases::new);
    let planned = crate::toggled!("VICTORY_V24_DIRTY_PLAN");
    // Work destinations remain relative until allocation succeeds.
    let mut work: Vec<(usize, &[(usize, usize)], usize)> = Vec::new();
    for (shadow, ranges) in dirty {
        let mut runs = Vec::new();
        let from = shadow.card_data() as usize;
        let (start, _) = shadow.span();
        for &(a, b) in ranges.iter().filter(|r| !short(r)) {
            let n = b - a;
            let source = from + a;
            let reused = aliases.as_mut().and_then(|aliases| {
                if n < 64 << 10 || n > CANONICAL_COMPARE_BUDGET
                    || aliases.lookups == 0 || aliases.remaining < n { return None; }
                aliases.lookups -= 1;
                let guest = usize::try_from(start.checked_add(a as u64)?).ok()?;
                let key = crate::inplace::canonical_alias_range(guest, n)?;
                // SAFETY: this is the same stable CPU side that the ordinary
                // moves read before submission. No new access to title memory.
                unsafe { aliases.reuse(key, source, at) }
            });
            if let Some(offset) = reused {
                runs.push((a, offset, n));
            } else {
                runs.push((a, at, n));
                moves.push((source, at as usize, n));
                at += (n as u64).next_multiple_of(16);
            }
        }
        let words: usize = if planned {
            // Classify pair chunks once and retain their prefix offsets.
            pair_chunks(ranges, |chunk, offset| work.push((from, chunk, at as usize + offset)))
        } else {
            ranges.iter().filter(|r| short(r)).map(|r| (r.1 - r.0) / 4).sum()
        };
        copies.push(Copy { runs, pairs: (at, words as u32) });
        at += (words as u64 * 8).next_multiple_of(16);
    }
    if at == 0 {
        return None;
    }
    let mut memory = memory(host, at)?;
    // Only unique destinations enter the parallel copier.
    for (_, to, _) in &mut moves { *to += memory.data; }
    if let Some(aliases) = aliases.as_ref().filter(|a| a.multiple) {
        static ROUND: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let count = ROUND.fetch_add(1, Ordering::Relaxed).wrapping_add(1);
        if count.is_power_of_two() {
            tracing::info!(count, saved = aliases.saved,
                compared = CANONICAL_COMPARE_BUDGET - aliases.remaining,
                keys = aliases.candidates.len(), "V26 immutable snapshot version reuse");
        }
    }
    if v27_alias_upload(){
        static ROUND:std::sync::atomic::AtomicU64=std::sync::atomic::AtomicU64::new(0);
        let count=ROUND.fetch_add(1,Ordering::Relaxed)+1;
        if count.is_power_of_two()||count%256==0{
            tracing::info!(count,saved_bytes=V27_ALIAS[0].load(Ordering::Relaxed),
                compared_bytes=V27_ALIAS[1].load(Ordering::Relaxed),
                hits=V27_ALIAS[2].load(Ordering::Relaxed),
                search_ns=V27_ALIAS[3].load(Ordering::Relaxed),
                "V27 contained immutable alias uploads");
        }
    }
    if let Some(aliases) = aliases.filter(|a| a.saved != 0) {
        static SAVED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let total = SAVED.fetch_add(aliases.saved, Ordering::Relaxed) + aliases.saved;
        if total == aliases.saved || (total >> 26) != ((total - aliases.saved) >> 26) {
            tracing::info!(saved = aliases.saved, total, "V24 canonical immutable snapshot bytes reused");
        }
    }
    if planned {
        for (_, _, to) in &mut work { *to += memory.data; }
    } else {
    for ((shadow, ranges), copy) in dirty.iter().zip(&copies) {
        let from = shadow.card_data() as usize;
        // (80,000 runs of some words a frame: in pieces of work.)
        let mut to = memory.data + copy.pairs.0 as usize;
        for ranges in ranges.chunks(RUNS_AT_A_TIME) {
            let words: usize = ranges.iter().filter(|r| short(r)).map(|r| (r.1 - r.0) / 4).sum();
            if words > 0 {
                work.push((from, ranges, to));
                to += words * 8;
            }
        }
    }
    }
    let one = |i: usize| {
        let (from, ranges, to) = work[i];
        let mut to = to as *mut [u32; 2];
        for &(a, b) in ranges.iter().filter(|r| short(r)) {
            for offset in (a..b).step_by(4) {
                // SAFETY: inside the copy's mapping (its CPU side, which
                // the thread that asked, and waits, alone writes in these
                // ranges) and inside the memory, which has room for every
                // pair, a piece of work's behind the last one's.
                unsafe {
                    let word = ((from + offset) as *const u32).read_unaligned();
                    to.write([offset as u32, word]);
                    to = to.add(1);
                }
            }
        }
    };
    let combined = crate::toggled!("VICTORY_V21_UPLOAD_OVERLAP") && !work.is_empty() && !moves.is_empty();
    if combined {
        // Pair records and bulk byte ranges occupy disjoint, aligned
        // destinations in this submission's private upload allocation.
        // One worker round overlaps their preparation. Split large moves
        // for load balance; retain a synchronous join before publication.
        let chunks = upload_chunks(&moves);
        crate::land::each_under(work.len() + chunks.len(), &|i| {
            if i < work.len() {
                one(i);
            } else {
                let (src, dst, len) = chunks[i - work.len()];
                // SAFETY: as for copy_all below; all destinations disjoint,
                // all source mappings held stable until the join returns.
                unsafe { std::ptr::copy_nonoverlapping(src as *const u8, dst as *mut u8, len) };
            }
        });
        V21_OVERLAP_ROUNDS.fetch_add(1, Ordering::Relaxed);
    } else {
        crate::land::each_under(work.len(), &one);
    }
    STATS[0].fetch_add(moves.iter().map(|m| m.2 as u64).sum(), Ordering::Relaxed);
    STATS[1].fetch_add(copies.iter().map(|c| c.runs.len() as u64).sum(), Ordering::Relaxed);
    STATS[2].fetch_add(copies.iter().map(|c| u64::from(c.pairs.1)).sum(), Ordering::Relaxed);
    if !combined { crate::shadow::copy_all(moves); }
    STATS[3].fetch_add(began.elapsed().as_micros() as u64, Ordering::Relaxed);
    memory.migration = migrate(host, &memory.buffer, at);
    Some(Own { memory, copies })
}

impl Own {
    /// Records the sends into `list`; the copies that `looked` says are in
    /// `COPY_DEST`, the others in the common state. Those with a "before" are
    /// left readable by compute shaders.
    ///
    /// # Safety
    /// An open list of ours, whose compute state is set anew behind this.
    pub(super) unsafe fn record(
        &self,
        host: &Host,
        list: &ID3D12GraphicsCommandList,
        dirty: &[(std::sync::Arc<Shadow>, Vec<(usize, usize)>)],
        looked: impl Fn(&Shadow) -> bool,
    ) {
        let source = self.memory.migration.as_ref().map_or(&self.memory.buffer, |m| &m.local);
        let read = D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE;
        let write = D3D12_RESOURCE_STATE_UNORDERED_ACCESS;
        let dest = D3D12_RESOURCE_STATE_COPY_DEST;
        let (mut first, mut last) = (Vec::new(), Vec::new());
        for ((shadow, _), copy) in dirty.iter().zip(&self.copies) {
            if crate::asked_for!("VICTORY_V25_UPLOAD") {
                let commands = contiguous_uploads(&copy.runs, |a,from,n| {
                    // SAFETY: the caller's; same resource and exact contiguous ranges.
                    unsafe { list.CopyBufferRegion(&shadow.buffer,a as u64,source,from,n as u64) };
                });
                V25_SEND[0].fetch_add(copy.runs.len() as u64,Ordering::Relaxed);
                V25_SEND[1].fetch_add(commands as u64,Ordering::Relaxed);
            } else {
                for &(a, from, n) in &copy.runs {
                    // SAFETY: the caller's; live buffers, ranges inside them.
                    unsafe { list.CopyBufferRegion(&shadow.buffer, a as u64, source, from, n as u64) };
                }
            }
            let mut state = (looked(shadow) || !copy.runs.is_empty()).then_some(dest);
            if copy.pairs.1 > 0 {
                if let Some(was) = state {
                    first.push(transition(&shadow.buffer, was, write));
                }
                state = Some(write);
            }
            let hashed = shadow.card_sides().is_some_and(|(_, before, _)| before.is_some());
            if let Some(was) = state
                && hashed
                && (!copy.runs.is_empty() || copy.pairs.1 > 0)
            {
                last.push(transition(&shadow.buffer, was, read));
            }
        }
        // SAFETY: the caller's; live objects.
        unsafe {
            if !first.is_empty() {
                list.ResourceBarrier(&first);
            }
            if let Some(pass) = pass(host)
                && self.copies.iter().any(|c| c.pairs.1 > 0)
            {
                list.SetComputeRootSignature(&pass.root);
                list.SetPipelineState(&pass.pso);
                list.SetComputeRootShaderResourceView(1, source.GetGPUVirtualAddress());
                for ((shadow, _), copy) in dirty.iter().zip(&self.copies).filter(|(_, c)| c.pairs.1 > 0) {
                    list.SetComputeRootUnorderedAccessView(2, shadow.buffer.GetGPUVirtualAddress());
                    const MOST: u32 = 64 * D3D12_CS_DISPATCH_MAX_THREAD_GROUPS_PER_DIMENSION;
                    let (at, words) = copy.pairs;
                    let mut done = 0;
                    while done < words {
                        let n = (words - done).min(MOST);
                        let constants = [at as u32 + done * 8, n];
                        list.SetComputeRoot32BitConstants(0, 2, constants.as_ptr().cast(), 0);
                        list.Dispatch(n.div_ceil(64), 1, 1);
                        done += n;
                    }
                }
            }
            if !last.is_empty() {
                list.ResourceBarrier(&last);
            }
        }
        self.wait_migration(host);
    }

    /// Called under the existing card submission ordering, after recording
    /// the snapshot consumer. Keep independent earlier graphics work ahead
    /// of the wait and do not wait on the CPU.
    pub(super) fn wait_migration(&self, host: &Host) {
        if let Some(slot) = &self.memory.migration {
            // SAFETY: querying this live fence is thread-safe. UINT64_MAX
            // means device removal, not a successfully completed copy.
            if crate::asked_for!("VICTORY_V25_UPLOAD") {
                let completed = unsafe { slot.fence.GetCompletedValue() };
                if completed != u64::MAX && completed >= slot.value {
                    V25_SEND[2].fetch_add(1,Ordering::Relaxed);
                    return;
                }
                V25_SEND[3].fetch_add(1,Ordering::Relaxed);
            }
            // SAFETY: the copy queue has already signalled this value.
            if let Err(e) = unsafe { host.queue.Wait(&slot.fence, slot.value) } {
                fail(format_args!("V24 snapshot migration graphics wait failed: {e}"));
            }
        }
    }

    /// The memory, to be kept until the submission has run.
    pub(super) fn memory(self) -> Memory {
        self.memory
    }
}

#[cfg(test)]
mod v24_spare_tests {
    use super::spare_limit;
    #[test]
    fn spare_limit_only_under_severe_pressure() {
        assert_eq!(spare_limit(768 << 20, Some(1024 << 20), true), 128 << 20);
        assert_eq!(spare_limit(768 << 20, Some(1536 << 20), true), 768 << 20);
        assert_eq!(spare_limit(768 << 20, None, true), 768 << 20);
        assert_eq!(spare_limit(768 << 20, Some(1024 << 20), false), 768 << 20);
    }
}

#[test]
fn v24_migration_admission() {
    assert!(migration_admit(32 << 20, 16 << 30, 12 << 30));
    assert!(!migration_admit(32 << 20, 16 << 30, 15 << 30));
    assert!(!migration_admit(1 << 20, 16 << 30, 0));
    assert!(!migration_admit(256 << 20, 16 << 30, 0));
    assert!(!migration_admit(32 << 20, u64::MAX, u64::MAX));
}


#[test]
fn v24_migration_capacity_boundaries() {
    assert_eq!(migration_capacity((8 << 20) - 1), None);
    assert_eq!(migration_capacity(8 << 20), Some(8 << 20));
    assert_eq!(migration_capacity((8 << 20) + 1), Some(16 << 20));
    assert_eq!(migration_capacity(128 << 20), Some(128 << 20));
    assert_eq!(migration_capacity((128 << 20) + 1), None);
    assert_eq!(migration_capacity(u64::MAX), None);
}


#[test]
fn v24_canonical_snapshot_reuses_only_equal_versions() {
    let a = vec![7u8; 64 << 10];
    let b = a.clone();
    let c = vec![8u8; a.len()];
    let key = (1, 0, a.len());
    let mut aliases = SnapshotAliases::new();
    unsafe {
        assert_eq!(aliases.reuse(key, a.as_ptr() as usize, 0), None);
        assert_eq!(aliases.reuse(key, b.as_ptr() as usize, 65536), Some(0));
        assert_eq!(aliases.reuse(key, c.as_ptr() as usize, 65536), None);
        assert_eq!(aliases.reuse((2, 0, a.len()), b.as_ptr() as usize, 65536), None);
        aliases.remaining = 0;
        assert_eq!(aliases.reuse(key, b.as_ptr() as usize, 65536), None);
    }
    assert_eq!(aliases.saved, a.len() as u64);
}
