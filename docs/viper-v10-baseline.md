# VIper V10.0 baseline protocol

Upstream snapshot: df2daafeb1b2170931cf7a6eddff6de254841d9c (VIctory-NVIDIA/foxhound lineage). Main remains untouched. No renderer modifications in V10.0.

Run only with a legally obtained title dump. Use a fresh checkout; do not copy saved menu settings from a previous build. Use a separate cache for each build if supported, preserve saves, and record actual settings from each log header.

## A/B protocol
1. Build release, warm up until shader compilation settles, then repeat the same 60-second route three times in each build. Record the same starting save, camera, console profile, actual render/output resolution, driver, system RAM and background processes. Do not change F1 settings during a run.
2. First compare Series S, title upscaling, frame generation disabled, frame interval capped at 30, and stock NVIDIA fork performance settings. Compare with the existing VIper baseline only when the measured resolution and scene match.
3. Separately compare uncapped performance and DLSS Quality. Never count generated frames as rendered FPS. DLSS upscaled FPS is not native-resolution FPS.
4. Retain full logs and comparable screenshots. Report median frame time, 95th percentile frame time, render FPS, preparation time, dropped draws/dispatches, copy bytes, VRAM/RAM and visible defects. Reject instability or a new major visual regression. A performance claim needs repeatable gains beyond run-to-run variance.

## Known differences (not fixed by V10.0)
The upstream launcher omits shaders 02384a60fda6f2d0 and 731a39171b568298 and defaults to an indirect-light approximation. The first is a known VIper wave64 failure; skipping it is not correct execution. Keep a separate correctness experiment with VICTORY_LEAVE_OUT overridden only after a safe baseline. Do not globally enable experimental wave-wide lowering. Existing V9.2d is a separate experimental branch/worktree, not merged here.

See README.md, scripts/play-foxhound.ps1, docs/findings.md and LICENSE for upstream claims, settings and attribution. Upstream recommends 32 GB system RAM; record memory pressure before interpreting benchmarks on a 16 GB machine.
