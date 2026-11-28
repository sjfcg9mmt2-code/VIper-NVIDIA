# VIper-NVIDIA · V20 development candidate

**Experimental infrastructure candidate — V19 remains the verified source baseline; V20 is not benchmarked or release-ready.**

![Status](https://img.shields.io/badge/V20-experimental-orange) ![License](https://img.shields.io/badge/license-GPL--3.0--or--later-blue) ![Benchmark](https://img.shields.io/badge/frame%20generation-off-informational)

V19 is the public name for the restored V11.9 renderer. It is our selected development baseline: real in-game rendering, conservative geometry handling, and measurable improvements to memory transfer and image stability. It is **not** a new renderer beyond V11.9, a native PC port, or a claim of console-quality rendering.

[Benchmark evidence](docs/V19-BENCHMARK.md) · [Technical release notes](docs/V19.md) · [Architecture](docs/architecture.md) · [Asset policy](docs/asset-policy.md)

## Project mission

VIper-NVIDIA pursues a correctness-first, hardware-native graphics compatibility architecture for NVIDIA GPUs. Prefer native hardware execution where equivalent semantics can be proven; retain conservative fallbacks where they cannot.

Our priorities are efficient resource ownership, accurate shader execution, native DXR research, bounded streaming and asynchronous scheduling. Performance milestones count genuinely rendered frames only, with render and output resolution disclosed. Frame generation is excluded. Each subsystem must be independently instrumented, tested and reversible.

Development proceeds using public API documentation, appropriately licensed references and independently authored synthetic fixtures. See the [V20 engineering roadmap](docs/V20.md). These objectives are not claims of implemented functionality.

## V19 measured status (not V20 results)

| Milestone | Evidence / status |
| --- | --- |
| Title execution and menu | Maintainer-observed |
| In-game rendering | Maintainer-observed; visual defects remain |
| Gameplay FPS, post-loading | **13.37 mean / 13.2 median / 16.4 peak** |
| All high-draw samples | **12.41 mean / 13.0 median** (17 samples, including transitions) |
| DLSS | Quality mode enabled in the measured run |
| Frame generation | Off in benchmark |
| Native ray tracing | Off; experimental builder is not a working V19 feature |
| Stable 30 FPS, full story, console parity | Not demonstrated |

Measured 28 November 2026 on an RTX 5060 Ti (16 GB VRAM), Ryzen 7 5700X, 16 GB system RAM and Windows. CPU/RAM are maintainer-reported; GPU and settings appear in the runtime log. Series S profile, DLSS Quality, CPU readback enabled. These are periodic rendered-FPS samples, not frame-weighted averages or native-resolution benchmarks. Independent replication is welcome.

The measured source was [d2fc6f5](https://github.com/sjfcg9mmt2-code/VIper-NVIDIA/commit/d2fc6f5e62bc9b109c44028694f8784e7c35606c). [Rollback abc5ce9](https://github.com/sjfcg9mmt2-code/VIper-NVIDIA/commit/abc5ce9ce56c20011ec7904c1a86f0749df6827d) restored that exact tracked tree. The V19 documentation update leaves renderer and launcher sources unchanged; the restored build has not been re-benchmarked since rollback.

## What V19 changes

V19 includes the cumulative V11.3–V11.9 development work. The final V11.9 increment includes:

- Continuous indirect-light blending and depth/radiance edge handling.
- Scoped reflection-energy limiting and thin-feature sharpening protection.
- Equivalent stale-page lookup and contiguous readback command coalescing.
- Indexed write-watch coverage and redundant refresh job elimination.
- Existing placed-order planner and guarded command-list batching (24 parts / 80 lists).
- Independent runtime controls and diagnostic counters for each final workstream.

These are targeted changes and approximations, not a replacement for correct native material, shadow or ray-tracing semantics. See [V19 technical notes](docs/V19.md) for precise scope, limitations and rollback controls.

## Build and test

For Windows developers with a legally obtained, compatible title dump. Do not submit or distribute game binaries, proprietary assets, keys, or unauthorized copies. The current tree has one inherited format-table exception with unresolved redistribution provenance; see [rights and provenance review](docs/rights-review.md). No legal clearance is claimed. V19 is a source baseline, not an independently verified downloadable binary.

Prerequisites: Git, Rust via rustup (the repository pins 1.98.1 and the Windows MSVC target), Visual Studio C++ Build Tools, recent NVIDIA drivers, SSD and compatible D3D12 runtime. The upstream project recommends at least 32 GB system RAM; our reported test used 16 GB. Other GPU/OS configurations are not independently certified by VIper.

From PowerShell:

```powershell
git clone https://github.com/sjfcg9mmt2-code/VIper-NVIDIA.git
cd VIper-NVIDIA
rustup toolchain install
cargo build --release --locked -p victory
```

The benchmark uses the existing NVIDIA Streamline integration; obtain the SDK through its official sources or the repository's existing SDK setup script. V19 uses the historical `v119` launcher stage. The renderer and launch scripts have not been renamed. See [technical notes](docs/V19.md) for the controlled profile and upstream setup references.

## V20 development candidate

V19 remains the stable comparison baseline on the main branch. This candidate contains independently controlled cache-key isolation, bounded texture queue selection, optional fresh-upload fairness and missing-pipeline diagnostics. It is not a completed architectural rewrite or a validated performance improvement. See [V20 validation and remaining work](docs/V20.md).

## V20 implementation roadmap

| Track | Priority | Status |
| --- | --- | --- |
| A — Memory ownership and allocation | P0 | Planned |
| B — Shader correctness and execution | P1 | Planned |
| C — Standalone hardware DXR research | P1 | Planned |
| D — Streaming and descriptor integrity | P0 | Initial queue candidate; further work planned |
| E — GPU scheduling and retirement | P0 | Planned |
| F — Rendering correctness | P0/P1 | Initial pipeline diagnostics; further work planned |

Current gate: native validation of the existing candidate. The [full V20 plan](docs/V20.md#execution-plan) defines deliverables, dependencies, independent diagnostics and release criteria. No new architecture or measured V20 gains are claimed.

## Quality priorities

Our target is repeatable 30 rendered FPS with accurate geometry, lighting, shadows, reflections and texture detail across interior-like and dense exterior-like workloads. Menu FPS and generated frames do not count toward that target. Native DXR, resource generation tracking, shader semantics, residency and temporal correctness are research objectives, not completed features.

We reverted V12.0 and V12.1 after regressions; their commits remain available in history. Future experiments should be independently gated, benchmarked on identical scenes and validated before replacing V19.

## Repository guide

| Document | Purpose |
| --- | --- |
| [V20 roadmap](docs/V20.md) | Native execution strategy, validation gates and candidate status |
| [V19 benchmark](docs/V19-BENCHMARK.md) | Source identity, sample evidence, comparison and limitations |
| [V19 technical notes](docs/V19.md) | Workstreams, configuration, diagnostics and fallback |
| [Architecture](docs/architecture.md) | Loader, HLE, shader translator and D3D12 backend |
| [Ray-tracing notes](docs/fork-ray-tracing.md) | Inherited RT implementation and unresolved risks |
| [DLSS notes](docs/dlss.md) | Inherited Streamline integration |
| [GPU replay](docs/replay.md) | Frame capture/replay for permitted local testing |
| [Rights review](docs/rights-review.md) | Open provenance concerns and publication rules |

## Reporting and review

Use GitHub Issues with the exact commit, GPU/driver, Windows version, profile, actual render/output sizes, frame-generation state and redacted play/crash logs. Include the scene and test duration. Do not upload game assets, extracted shaders, screenshots or proprietary data; follow the [asset policy](docs/asset-policy.md).

For contributions and rights concerns, see [CONTRIBUTING.md](CONTRIBUTING.md) and the [rights and provenance review](docs/rights-review.md).

## Credits and license

VIper is an independent fork, built on [VIctory-NVIDIA](https://github.com/trustno1-coder/VIctory-NVIDIA), [foxhound](https://github.com/readmet3xt-lab/foxhound), [Marvisak's VIctory](https://github.com/Marvisak/VIctory), and contributions across the broader community. Additional upstream contributors include [fxceless/victory-fork](https://github.com/fxceless/victory-fork), [avatarmanz/VIctory-7900XTX](https://github.com/avatarmanz/VIctory-7900XTX), [codec-d/cool_fox](https://github.com/codec-d/cool_fox), [DexNom/VIctory](https://github.com/DexNom/VIctory), [Belobug/VIctory-Belobug-AMD](https://github.com/Belobug/VIctory-Belobug-AMD), [FQY55kai/ZJOU-VICTORY](https://github.com/FQY55kai/ZJOU-VICTORY), [myokex/victory-amd](https://github.com/myokex/victory-amd), Spexivus, joroyt, tightfall, Joshua Odom, Geckomacabre, cxy0072019-sketch and Flyander. XCL (GPL-2.0-only) is credited upstream as a reference, not imported code. Upstream also credits Claude Code for AI-assisted development.

Full original attribution and notices remain in the historical [NVIDIA README](https://github.com/sjfcg9mmt2-code/VIper-NVIDIA/blob/abc5ce9ce56c20011ec7904c1a86f0749df6827d/README.md#credits), [foxhound README](https://github.com/sjfcg9mmt2-code/VIper-NVIDIA/blob/121c53db42cc221b56bb7d9b0a253a150f8aea83/docs/README-foxhound.md#credits) and [fxceless README](https://github.com/sjfcg9mmt2-code/VIper-NVIDIA/blob/121c53db42cc221b56bb7d9b0a253a150f8aea83/docs/README-fxceless.md#credits).

GPL-3.0-or-later; see [LICENSE](LICENSE) and the explicit format-table exception in [asset policy](docs/asset-policy.md). NVIDIA technologies belong to NVIDIA. Not affiliated with NVIDIA, Microsoft, Rockstar Games or Take-Two.
