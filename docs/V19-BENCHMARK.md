# V19 benchmark evidence — 28 November 2026

V19 is a documentation name for the measured V11.9 renderer, not a new performance result.

## Provenance

- Original source: `d2fc6f5e62bc9b109c44028694f8784e7c35606c`
- Restored source: `abc5ce9ce56c20011ec7904c1a86f0749df6827d`; identical Git tree to original
- Tested binary SHA-256: `E71682B30DF9AF879C745F39CF333F1E28220E4EDE17D1531366CB6EAE9BEDBA`
- Source log: `victory-nvidia-20261128-212600.log` (maintainer-supplied, redacted aggregate below)
- GPU: RTX 5060 Ti; maintainer reports 16 GB VRAM, Ryzen 7 5700X, 16 GB RAM.
- Log: Windows build 26300, NVIDIA driver 617.42.0, Streamline 2.14.16, host shader model 6.8, 32-lane host waves.
- Series S profile, DLSS Quality (scene scale 0.6666667), no frame generation, RT builder off, CPU readback on. The log does not establish actual per-frame internal/output dimensions; this is not a native-resolution test.
- Strict geometry, fine ownership, placed-order planner on; join parts 24, lists 80. See the actual V11.9 launcher.

## Method

Parse periodic `victory_gpu::host` FPS and draws/frame entries. Use >=1,000 draws/frame as an operational high-draw proxy, not proof of identical gameplay scenes or successful imagery. Arithmetic sample mean and median are not frame-weighted throughput or 1% lows. Show all qualifying samples including transitions, and separately the continuous post-loading segment. No menu-only FPS, generated-frame FPS or synthetic tests are credited.

## All qualifying V19 samples

UTC time | FPS | Draws/frame | Segment
--- | ---: | ---: | ---
10:28:46 | 0.6 | 2612 | transition
10:28:51 | 9.9 | 1856 | transition
10:29:12 | 8.4 | 5113 | post-loading
10:29:17 | 8.6 | 4669 | post-loading
10:29:22 | 12.5 | 4515 | post-loading
10:29:27 | 11.8 | 5945 | post-loading
10:29:33 | 16.0 | 3067 | post-loading
10:29:38 | 16.3 | 2290 | post-loading
10:29:43 | 15.1 | 2651 | post-loading
10:29:48 | 16.4 | 2658 | post-loading
10:29:54 | 13.3 | 5241 | post-loading
10:29:59 | 12.9 | 3795 | post-loading
10:30:04 | 12.8 | 4994 | post-loading
10:30:09 | 16.4 | 2571 | post-loading
10:30:14 | 13.0 | 4181 | post-loading
10:30:19 | 13.2 | 4137 | post-loading
10:30:25 | 13.8 | 4128 | post-loading

All 17 samples: mean 12.41, median 13.0, range 0.6–16.4 FPS. Post-loading 15 samples spanning about 73 seconds: mean 13.37, median 13.2, range 8.4–16.4 FPS. The first two samples are omitted only from the explicitly labeled post-loading metric because a low-draw/loading interval follows them.

## Historical comparison: uniform high-draw filter

| Version | Source commit (short) | Log time (local filename) | Samples | Mean FPS | Median FPS | Peak FPS |
| --- | --- | --- | ---: | ---: | ---: | ---: |
| V11.6 | 1fd9a6e | 205429 | 22 | 12.77 | 12.55 | 15.9 |
| V11.7 | 4a26ea6 | 210356 | 14 | 13.23 | 13.0 | 16.5 |
| V11.8 | 37171bf | 211250 | 30 | 12.62 | 12.7 | 20.5 |
| V11.9 / V19 | d2fc6f5 | 212600 | 17 | 12.41 | 13.0 | 16.4 |
| V12.0 | f8e7166 | 214038 | 7 | 12.43 | 11.8 | 17.8 |
| V12.1 RT off | fb84a13 | 215810 | 15 | 5.41 | 3.5 | 10.0 |
| V12.1 RT on, first attempt | fb84a13 | 220222 | 0 | — | — | — |
| V12.1 RT on, second attempt | fb84a13 | 220521 | 12 | 2.16 | 2.3 | 3.4 |

V11.7 leads the untrimmed mean; V11.8 has the highest isolated sample. V19 was selected for its post-loading segment and cumulative renderer work, not because it wins every metric. Runs differ in duration, transitions, cache state and scene; the modest differences among V11 versions are not conclusive speed gains. V12.1 RT runs were reported as black screen / severely slow. High draw count does not prove a correct frame.

## Replication

Use a release build, warm the cache, record actual resolution and settings, keep frame generation off, and repeat an identical 60-second route at least three times per configuration. Record raw frame times, dropped operations, visible defects and CPU/GPU workload. Report full runs and predeclared steady-state windows separately. Use a separate cache per source configuration where supported, preserve saves, record the starting camera/save, driver, background load and actual render/output resolution. Compare capped and uncapped runs separately, and keep the console profile and upscaler constant within each A/B pair. Report median and 95th-percentile frame times, copy bytes, preparation time, RAM/VRAM, and reject major image or stability regressions. Raw captures stay local under the asset policy. The [original V10 protocol](https://github.com/sjfcg9mmt2-code/VIper-NVIDIA/blob/121c53db42cc221b56bb7d9b0a253a150f8aea83/docs/viper-v10-baseline.md) remains in history.

This is maintainer evidence, not independent certification. Raw logs are retained privately and can be redacted for review. No game files, screenshots, shader dumps or user filesystem paths are published. The restored revision has not received a new gameplay run.
