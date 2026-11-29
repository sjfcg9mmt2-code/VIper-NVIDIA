# V23.0 native architecture foundation

Baseline: bd8ceb1e1cc74fe7ce400fe13ceea7fc601af1cf. No runtime changes. Windows D3D12 remains primary; Vulkan research separate. No frame generation. Public/appropriately licensed dependencies and synthetic or authorised test assets only.

## Initial source audit
- Workspace already uses windows/windows-sys 0.62.2/0.61.2; victory-gpu enables D3D12, DXGI and FXC. Do not treat Windows graphics APIs as missing dependencies.
- zlib-rs 0.6.8 is already SIMD-enabled CPU DEFLATE; libdeflate must beat it end to end, not a naive baseline.
- victory-gpu build.rs fingerprints translator sources and Cargo.lock for shader cache invalidation. Preserve that mechanism.
- victory-hle already owns the system API compatibility surface. Public GDK is development infrastructure, not a drop-in replacement for console APIs.
- V22 upload metrics and storage metrics remain the baseline. The legacy upload failure publication issue is unresolved.

## SDK boundary
Public GDK: https://github.com/microsoft/GDK
Public documentation: https://learn.microsoft.com/en-us/gaming/gdk/docs/gdk-dev/intro/introduction
GDKX targets Xbox hardware; no local archive authenticity, licensing or Windows runtime compatibility has been established. Do not import restricted binaries, headers, compiler outputs or samples. No automatic acquisition or execution of local SDK files.

## Dependency review gates
native-dependencies.json pins source references where resolved; pins are not approvals or package versions. Review licenses including GPL-3.0-or-later compatibility, transitive dependencies, supported Windows x64 ABI, maintenance, security and redistribution before integrating. nvCOMP and Agility SDK require separate version/licensing selection. NVRHI and NRI are alternative candidates, not stacked layers.

## Benchmark gates
Use synthetic buffers/textures, standard shaders and known-output assets. Record device/driver, SDK version, backend, workload hash, warm/cold cache, CPU wall time, GPU timestamp duration, bytes transferred, p50/p95/p99 latency, peak committed/resident bytes and correctness. Five matched repetitions after warmup; report median and range. No frame generation. Do not infer frame-time savings by adding overlapping worker counters.
1. Allocation: existing native D3D12 versus D3D12MA; identical size/lifetime distribution, fragmentation, allocation time and memory usage.
2. Resource state/lifetime: compare native D3D12 with NVRHI or NRI in isolated sample, test barriers and fence retirement; no bypass of dependencies.
3. Storage: Microsoft DirectStorage sample, CPU zlib-rs and nvCOMP with compatible generated data; include transfers and contention. Do not equate DEFLATE and GDeflate.
4. Shader: standard HLSL/DXIL validation, pipeline cold/warm creation and output checks.
5. Vulkan: independent matched synthetic workloads; no production backend change before evidence.
Adopt only if correctness matches, no stability regression and repeatable end-to-end benefit; provisional threshold 10% median workload improvement with no material p95 regression. This threshold is a decision rule, not a measured result.

## Next delivery
Standalone native memory and decompression prototypes after dependency review. No dependency is linked by this commit. No Windows tests executed. Run scripts/v23-host-inventory.ps1 to collect non-invasive environment facts; it does not install or execute SDK components.
