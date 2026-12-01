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


## Stage 2 validation and stage 3a (2026-12-01)

Reported Windows validation: 15 software tests passed in 0.08 s; RTX NVIDIA staged and GPU upload hardware cases each verified 1 GiB across 256 flights and 1,008 partial spans, zero stored D3D12 errors. These tests are separate from the runtime and do not prove a unified production backing allocator.

Stage 3a compiles the canonical ledger into the Windows GPU crate. In-place section mapping and unmapping events feed the opt-in V27 observer under the existing VIEWS ordering. Section generation + offset identifies shared physical pages. The observer is bounded to 524,288 tracked virtual pages, skips unaligned/partial views and reports logical page counts (not physical committed/resident bytes). On a model conflict it stops observation; legacy behavior is unchanged. It neither tracks arbitrary private allocations nor owns CPU/GPU writes, actual D3D12 backing, or fences. An observation build is not a benchmark.

Run from the repository root on Windows:
    cargo test -p victory-gpu --lib umcl_ -- --nocapture

Expected: 17 candidate tests (15 stage 2 plus 2 observer tests). For a subsequent real-title diagnostic run set VICTORY_V27_OBSERVE=1 in the process environment before starting the existing launcher. Look for "V27 section mapping observer" and "V27 observer stopped" messages. Disable by unsetting the variable before launch. A skipped count means coverage is incomplete, not a successful observation of those mappings.


## Stage 3b — canonical page lookup

Stage 3a's Windows candidate tests were reported as 18 passing. Stage 3b adds stable ledger physical IDs and a reverse map to the legacy section-generation/offset identity ABI. The actual canonical_page entry point used by memory.rs now calls this resolver while VIEWS is held. With VICTORY_V27_OBSERVE=1, it compares the new result to the legacy result and returns the candidate only on agreement. Unknown/uncovered mappings retain the legacy result. Any mismatch disables observation for the remainder of the process. No change to invalidation, ownership, allocation or fence logic yet.

Run cargo test -p victory-gpu --lib umcl_ -- --nocapture (one additional explicit candidate test versus stage 3a). Then a diagnostic title run with VICTORY_V27_OBSERVE=1 should produce "V27 canonical identity lookup" counters (verified and uncovered) alongside the existing mapping counters. Absence of verified lookups is not evidence of parity. A "V27 observer stopped" line blocks promotion. Diagnostic timings are not performance benchmarks. No requirement to run the standalone hardware harness again unless its code changes.


## Stage 3c — active canonical arena backing ownership

Stage 3b was reported as 19 candidate tests passed. Stage 3c replaces the canonical arena bookkeeping in memory.rs with umcl_backing_v27::Ownership. The existing V24 canonical arena setting still governs this path. Reserve actual existing arena slots, capture the initial contents, publish before directory insertion, attach aliases only to published backing, abort unpublished reservations, and quarantine published backing after its final alias is released. Quarantined slots are not recycled, and conflicting reservations are withheld rather than risking use-after-free. Three explicit registry tests cover publication, alias retirement, rollback, slot collisions, and separation of capture epochs from publication.

Validation: cargo test -p victory-gpu --lib umcl_ -- --nocapture (expected three additional tests, 22 total if previous selection is unchanged). This changes an active core memory path, but does not replace the backing D3D12 allocator, guarantee real GPU completion, or eliminate legacy shadow copies. Live mapping parity and runtime correctness still need a diagnostic run; subsequent reuse must be proven against command recording and all queue completion fences. Do not recycle quarantined slots merely on frame age.


## Stage 3d — retirement proof instrumentation

Stage 3c was reported as 22 candidate tests passed. Stage 3d records the lifetime of HostList recordings that bind the raw-address directory, including closed recordings that may be submitted again, through a token in Deferred. Actual direct-queue signals (including errors) and GetCompletedValue samples are observed under Host::submitted. The tracker distinguishes outstanding recording references from completed submitted work, and permanently fails closed on a signal failure, device removal, or fence regression.

Enable with VICTORY_V27_OBSERVE=1 at startup. Look for "V27 retirement proof probe (no recycling)" with recordings, required, completed, failed, direct_quiescent. Four new candidate tests cover recording discard/resubmission, fence completion, signal failure, device removal, and regression. Run cargo test -p victory-gpu --lib umcl_ -- --nocapture (expected 26 if previous selection is unchanged).

Important: direct_quiescent is a diagnostic, not permission to recycle. Raw-address shaders may follow pointers to any page and recorded lists may retain directory/backing snapshots. The observer does not yet prove all alternate queue accesses, CPU-side snapshots or future command recording boundaries; it is not a per-slot proof. Published backing remains quarantined. No frame-age eviction, no blocking global fence, and no actual slot recycling introduced. Before enabling recycling, establish complete consumers and snapshot lifetimes, then atomically validate quiescence against the recording/mapping lifecycle under a consistent lock order. Test in live diagnostic mode before promotion.


## Stage 3e — reclamation eligibility audit

Stage 3d was reported as 26 candidate tests passed. Stage 3e introduces an explicit seven-condition evidence gate and exhaustive 128-combination tests. Runtime reporting aggregates quarantined slots by arena and samples recording retirement, direct fence completion, directory upload progress, backing upload/writer progress, missing other-consumer proof, and tracker health. A zero journal pair only indicates no tracked pending work; it is not proof of complete coverage. The gate currently fails closed because alternate copy-queue, CPU landing and directory snapshot lifetimes have not been established. No published slot recycling is enabled. This is not a performance benchmark.

Run cargo test -p victory-gpu --lib umcl_ -- --nocapture (expected 28 with unchanged selection). A single live diagnostic run is now required: rebuild the release victory executable and use scripts/play-viper-v11.ps1 with -V27Observe -CanonicalArena -V24 -Umcl 1 alongside the established V25/V26 configuration. The new switch is explicit and resets to off for ordinary launches. Capture "V27 section mapping observer", "V27 canonical identity lookup", "V27 retirement proof probe" and "V27 reclamation audit" lines. Missing evidence is not a pass. The probe samples coarse per-arena journal counters and is not a synchronized per-slot proof. The separate readback copy queue and CPU landing/snapshot ownership must be instrumented or excluded by construction before enabling real recycling.


## Stage 4a — shadow memory replacement entry point

Stage 3e: user reported 28 candidate tests passed. The subsequent live run with the rebuilt executable confirmed observer, retirement and reclamation diagnostics; no canonical arena backing was exercised. Defer raw-directory slot reuse until there is actual workload coverage and complete retirement proof. Focus on the larger registered buffer, loose window and exact-view shadow paths.

Stage 4a introduces umcl_shadow_v27 and VICTORY_V27_SHADOW=1 (launcher -V27Shadow). Shadow::writing uses a sorted exact interval subtraction for pending CPU-side snapshots, preserving previously captured bytes, existing relay declarations, and legacy snapshot storage. The original algorithm remains available when the switch is off. Four tests include 10,000 deterministic randomized byte-mask comparisons and generation-scoped overlap cases. Expected candidate count: 32 if previous selection is unchanged.

The opt-in shadow census samples registry entries at most once per ten seconds, deduplicates by Shadow ID, excludes in-place buffers, and computes exact generation-scoped mapped byte union across registered, loose and exact mirrors. It logs "V27 shadow mirror census (non-atomic, not savings)" with mapped, unique, overlap and unknown bytes plus busy registries. Counts are coverage estimates, not memory commitment or proven redundant allocation. Registry sampling is non-atomic; busy registries may be omitted, and unregistered but still referenced shadows are not counted. It does not authorize alias sharing or eviction.

Next: separate backing identity from virtual view identity, classify compatible ranges and descriptor offsets, establish generation invalidation and shared-write ownership, then move staging/snapshot allocation to bounded fence-retired backing. Never share a writable D3D12 buffer merely because two current virtual ranges have the same physical location. No live allocation sharing or sparse snapshot storage enabled in 4a. Test locally before any subsequent live run.


## Stage 4b — view identity and owned backing split

Shadow now contains an exclusive ShadowBacking (D3D12 resource, mapped pointer, GPU address and resource width cache), separately from the virtual span and generation-scoped ViewIdentity. Deref preserves the existing resource access API; no GPU resource sharing, allocation substitution, or write ownership change occurs in this stage. When -V27Shadow is enabled, construction records a contiguous physical section interval if the entire span can be resolved, including single-view sections. Unknown/scattered coverage stays unknown.

The census compares the originally recorded identity to current mappings and groups unchanged fully resolved mirrors by exact section generation, offset, length, resource width and broad backing class. Logs "V27 shadow backing candidates (identity only, no sharing)" report identity changes, candidate groups, nominal duplicate widths, and groups with declared writes. These are non-atomic estimates, not proof of compatible D3D12 layout or read-only use. In particular remaps back to identical section/offset are not a distinct identity, and write declarations are not exhaustive. No reuse or invalidation decision uses these counts.

Three additional unit tests cover independent virtual addresses, generation changes, range containment/overflow, and incompatible width/class grouping. Expected umcl_ count: 35, assuming the previous 28 plus 4a's four tests. Stage 4a and 4b can be compiled/tested together. Windows compilation and gameplay remain unverified after these commits. Stage 4c must resolve the real descriptor/address offsets, backing layout and write/readback ownership before sharing resources. The legacy storage layout still owns each backing independently.


## Stage 4c–f — consolidated runtime candidates

User verified stage 4b after the tracing field fix: 35 tests passed. The next consolidated push provides the following independently opt-in candidates, all default off:

- `-V27Reuse` / VICTORY_V27_REUSE: actual Arc<Shadow> reuse for registered resources with the identical virtual start and length, equal resolved section interval, unchanged global mapping epoch, equal resource width and ordinary host mirror (not in-place, mapped-on-card, card-backed, loose or changes-only). Requires `-V27Shadow`. Sharing the full Shadow shares pending declarations, snapshots, dirty tracking and the host buffer; no sharing across different virtual bases. Reuse is limited to entries currently in BUFFERS. Current mapping identity is sampled, not a new synchronization proof; legacy title memory/remap and GPU lifetime rules still apply. The global epoch is conservative and may reject most candidates during streaming. Logs cumulative reused count and nominal avoided resource width; not measured physical commitment.
- `-V27Writes` / VICTORY_V27_WRITES: exact interval-union index maintained under the pending declaration lock. Snapshot gaps and positive overlap queries use the index; exact flight declarations remain authoritative for retirement, and degenerate ranges retain legacy behaviour. Overlapping declarations are not removed by retiring one flight.
- `-V27Snapshots` / VICTORY_V27_SNAPSHOTS: tighter fit for retired CPU snapshot vectors and pressure-aware idle capacities (16/64/256 MiB). This is a retention policy, NOT replacement of the full-size live before-image. Existing raw-pointer consumers in scan, merge and landing still need migration before sparse live storage is safe.
- `-V27RetirePool` / VICTORY_V27_RETIRE_POOL: nonblocking async disposal of already-retired CPU snapshot vectors only, strict aggregate 64 MiB outstanding cap (queued plus worker), two queued batches, inline fallback on pressure, worker failure or saturation. No GPU resource reuse or new fence proof is asserted.

New tests: same-view epoch/layout compatibility, overlapping write retirement, randomized interval union, snapshot fit/budget, and concurrent async disposal byte admission. Expected `umcl_` test count 40. Windows compilation and runtime effectiveness remain unverified. Do not call stage 4 complete: cross-virtual alias backing, sparse live snapshots, actual pooled GPU allocations and complete queue retirement ownership are still outstanding. Use a consolidated Windows test before release build; preserve all switches independently for A/B. No game boot is required until compilation passes.


## Stage 4g–j — independent benchmark candidates

User verified 40 selected unit tests for stage 4c–f. This consolidated update includes one opt-in live backing candidate and three isolated architecture benchmarks. It does **not** mark production cross-address sharing, GPU pooling or unified writeback complete.

- 4G: checked cross-address binding offset translation, range bounds and generation validation. CPU benchmark compares eight independent byte mirrors against one canonical backing with identical logical writes and reads; final bytes must match. This is a model, not title descriptor or GPU writeback integration.
- 4H: `-V27Sparse` / VICTORY_V27_SPARSE (requires -V27Shadow in launcher) enables sparse CPU before-images for spans at least 1 MiB with legacy kept snapshots disabled. Reserve a stable Windows virtual interval, commit only touched 4 KiB pages before publishing raw pointers; never relocate/decommit while the snapshot lives. Existing copy-back and landing consumers check committed coverage; placed copies commit their explicit write range. Reservation failure falls back to legacy dense storage; commit failure or uncommitted consumer fails explicitly, since moving a live snapshot would invalidate raw pointers. This guards commitment, not initialization/version correctness; existing declared range and retirement contracts still apply. Sparse storage is released only at original retirement/drop. Reports reserved vs committed bytes, commitment calls/time and reservation failures. The isolated benchmark compares eager Windows commitment with sparse Windows commitment for identical page touches, not actual legacy Vec allocator behavior or measured process RAM.
- 4I: real D3D12 hardware harness `--compare` compares four fence-retired reusable default resources against fresh committed backing per flight; identical upload/compute/readback work and byte verification. Independent QueueProof checks each required queue and sealed recording state, but is not yet connected to live GPU allocation. Hardware timing excludes initial four allocations in both arms and is debug-layer dependent. No production heap suballocation or descriptor lifetime proof.
- 4J: isolated CPU model of versioned canonical ownership with existing Ledger, initial full synchronization, then exact dirty transfers vs full copies; simulated fence completion only, identical final bytes. Does not grant live memory ownership.

Run `experiments\umcl\bench-v27-stage4.cmd` in x64 VS Developer PowerShell/Native Tools prompt. Optimized Rust tests first (expected 44 passed and 3 ignored benchmark tests, assuming the previous count), then each isolated benchmark separately, plus actual NVIDIA GPU comparison. Script stops on first failure. Compare each BENCH 4G/4H/4I/4J line separately; no game boot needed. These are scoped microbenchmarks, not controlled gameplay A/B. Windows compilation and benchmark execution have not yet been verified. Cross-address sharing and GPU pooling remain prohibited in production until offsets, alias-aware writes, descriptor and recording lifetime, transfer/landing and every real queue retirement are integrated.


## Stage 4 production integration — private transfer ownership and relay candidates

User reported 44 correctness tests passed, 3 ignored then explicitly run benchmark tests, plus actual D3D12 comparison with zero stored debug errors. Microbenchmarks: 4G 3.265/0.778 ms and 8/1 MiB backing; 4H 16.569/16.267 ms and 2048/16 MiB cumulative commitment; 4I 204.943/85.315 ms and 256/4 default backing allocations; 4J 4.544/0.730 ms and 268500992/327680 bytes. These are not gameplay measurements.

This production candidate extends the existing private submission snapshot path and relay:
- `-V27AliasUpload`: independently opt-in to sharing immutable staged payloads across alias intervals, including aligned contained subranges. Generation, containment, 16-byte source alignment, stable source lifetime and exact byte equality required; bounded by existing comparison/lookup budgets. Destinations remain distinct, so no shared mutable shadow or descriptor-state assumption. Logs cumulative contained-hit bytes, compare bytes, hits and search time. Existing equal-size reuse remains separately counted by the V24/V26 paths.
- `-V27Sparse`: stable virtual-address CPU before-images already integrated; allocation-free coverage queries and redundant-commit avoidance now apply to the actual snapshot/readback path.
- `-V27GpuPool`: private submission upload resources use tighter power-of-two size classes (256 KiB minimum instead of 8 MiB) and a pressure-aware retired capacity cap of at most 256 MiB. A real direct queue fence is stamped after Signal in both submission modes; card_done's existing CPU retirement path now additionally checks actual direct completion and any migration-copy completion before returning a slot. Failed proof retains the resource and terminates; do not recycle on device removal or absent evidence. This is an enhancement of the existing private upload/migration pool, not general reusable writable title GPU allocations. Logs allocation/reuse/retirement counts and allocation CPU time.
- `-V27Versions`: opt-in exact newest-send interval index in SentRuns. Older versions of overlapping send coverage are redundant for the relay's stale readback exclusion predicate; max version per byte preserves the union of sends newer than a fetch. No change to declared write ownership or to actual data currency. Logs planning time, input ranges, peak interval count and query counts. Requires -V27Shadow for counters.

Six new selected unit tests expected (50 passed, 3 ignored benchmark cases) cover contained exact-byte reuse, resource sizing/fence validity, newest-send overlap equivalence and sparse coverage. Windows compilation, real workload coverage and independent gameplay performance remain unverified. All new switches default off. Cross-address mutable shadow backing, production GPU heap suballocation and complete canonical ownership of arbitrary title/GPU writes remain outstanding; do not claim the full redesign is complete. A single combined instrumented live test can establish coverage and regressions; separate controlled on/off tests are needed for causal per-feature FPS deltas.
