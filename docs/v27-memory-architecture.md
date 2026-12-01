# V27 — memory architecture replacement, stage 1

Base: V26 sync-efficiency. This is a candidate ledger and executable unit-test model, not an active replacement of memory.rs or shadow.rs. No game launch is needed for stage 1.

## Invariants

- Every mapped virtual 64 KiB page resolves to a canonical physical identity. Aliases share versions, residency and lifetime.
- At least one copy holds the current version of any idle mapped page. Partial writes and reads require a current copy. Full-overwrite operations require a backend proof that all bytes are written.
- Reservations charge the destination budget before allocation. Budget reductions can leave existing commitment above budget; further growth stops. Unsubmitted work can roll back, but submitted work cannot.
- A copy or write becomes visible only after the correct queue fence completes. Reject wrong-queue, early, duplicate and device-removal completion. A reused virtual address never reuses a physical identity.
- Never evict the sole current copy. No unmap while a page is in flight. No silent zero reads of an absent valid page.
- Range reservations and batch submission/retirement validate all entries before publishing state; failed reservations roll back.
- Model allows one outstanding operation per physical page, deliberately conservative. No global GPU fence is implied.

## Test

From repository root, in CMD or PowerShell with Rust installed:

    rustc --edition=2024 --test crates/victory-gpu/src/umcl_v27.rs -O -o umcl-v27-tests.exe
    .\umcl-v27-tests.exe --nocapture

Or use the existing crate:

    cargo test -p victory-gpu --lib umcl_v27 -- --nocapture

The 16 GiB case models 262,144 pages without allocating 16 GiB. Churn, alias, range, budget, stale ticket, early fence, and missing/stale accesses are tested. The tests do not establish physical allocation, byte coherency, PCIe throughput, or performance.

## Integration gates (not implemented by stage 1)

1. Build and run tests on Windows. Add a byte-accurate host/device backing harness with actual copy checks and randomized alias/lifetime cases. Handle subpage overlapping placed resources and mixed CPU/GPU writes before claiming equivalence.
2. Connect allocation/free/map/remap notifications and physical heap identity to the ledger in observational mode. Compare with legacy shadow and arena mappings; distinguish title-owned physical allocations from cached/transient copies. Account for real heap allocation granularity, alignment, fragmentation, staging and OS budgets. Do not allocate a real D3D12 heap per page.
3. Implement a backend for pooled host-visible and device-local backing, with fence-retired leases, exact dirty ranges and write tracking. Reserve before allocation, cancel only before submission, retain failed submitted work until device reset/known retirement. CPU writes and CPU readbacks need explicit completion semantics, not fictitious GPU fences.
4. Connect real command-list access discovery, descriptor/resource lifetime and copy/direct/compute fences. Batch by dependencies; permit proven parallel readers and independent pages. Unknown shader-derived addresses cannot be made valid by metadata alone: pre-reside validated reachable ranges or provide a proven safe fallback. Never blindly replay side-effecting dispatches.
5. Add central residency and demand-driven streaming. Prioritise dependencies of ready draws, geometry and textures; trim retired clean copies, preserve authoritative bytes. Remove duplicate old policies only after measured parity.
6. Enable a startup-only opt-in backend after correctness tests. Keep legacy path intact; compare identical scenes and resolution, capture peak RAM/VRAM, actual bytes copied, missing valid accesses, first-visible asset latency, p95 frame time and image correctness. Separate correctness diagnostics from FPS benchmarks.

A ledger by itself cannot emulate coherent unified physical memory on a discrete GPU. The new model must own real resource transitions before any claim of runtime improvement.
