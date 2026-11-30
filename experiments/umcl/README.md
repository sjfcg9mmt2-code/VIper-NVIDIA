# UMCL v0.1 experimental ledger

Run from the repository root with a current Rust compiler:

```cmd
rustc --edition=2021 --test -O experiments/umcl/ledger.rs -o umcl-tests.exe
umcl-tests.exe --nocapture
```

This is a serialized metadata model, not a GPU allocator or Xbox ABI implementation. Physical identifiers are abstract and no bytes are transferred. The caller must prove actual transfer completion before confirm_shared. GPU readers, multi-page transactions, multiple queues, physical residency and real hardware fences are not implemented. Do not connect to production until those contracts are implemented and validated. The 40-bit limit follows VIper's existing shader addressing, not a claim about every Xbox address space.

## Validation gates
1. Unit tests: overlapping mappings, alignment/overflow, alias versions, stale fence rejection, lifetime and 100,000 deterministic alias churn iterations.
2. Next: byte-level reference model, randomized multi-page operations, simultaneous readers and writers, multi-queue fence identities, bounded metadata and reclamation.
3. D3D12 device tests: upload/default/readback heaps, actual byte comparisons, GPU upload feature detection and fallback, debug layer and device removal diagnostics.
4. Stress: saturate local/nonlocal DXGI budgets, concurrent streaming, repeated eviction/reload, fragmented allocations, long-running copy/compute/graphics queues. Test with ReBAR on/off and integrated/discrete hardware. No artificial memory exhaustion outside bounded test allocations.
5. Integration: opt-in shadow comparison with existing VIper path, no default renderer changes. Record p50/p95/p99 frame time, bytes copied, faults, stalls, peak RAM/VRAM, corruption and asset latency; compare identical runs with frame generation disabled. No correctness regressions or silent missing accesses. No FPS claim before hardware results.
