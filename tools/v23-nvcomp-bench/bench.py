"""Synthetic gzip CPU vs nvCOMP decode benchmark; no title files."""
import argparse
import gzip
import hashlib
import importlib.metadata as metadata
import json
import platform
import random
import statistics
import subprocess
import time

PIN = "6.0.0.12"
PACKAGE = "nvidia-nvcomp-cu13"

def log(**fields):
    print(json.dumps(fields), flush=True)

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--mib", type=int, choices=(4, 16, 64), default=16)
    parser.add_argument("--chunk-kib", type=int, choices=(64, 128, 256, 512), default=256)
    parser.add_argument("--device", type=int, default=0)
    args = parser.parse_args()
    version = metadata.version(PACKAGE)
    if version != PIN:
        raise RuntimeError(f"Expected {PACKAGE} {PIN}; found {version}")
    from nvidia import nvcomp
    try:
        smi = subprocess.run(["nvidia-smi", "--query-gpu=index,name,driver_version,compute_cap",
                              "--format=csv,noheader"], capture_output=True, text=True, timeout=10)
        gpu_inventory = smi.stdout.strip() if smi.returncode == 0 else "query failed"
    except (OSError, subprocess.TimeoutExpired):
        gpu_inventory = "unavailable"
    log(event="environment", package=PACKAGE, version=version,
        python=platform.python_version(), system=platform.system(),
        device=args.device, gpu_inventory=gpu_inventory,
        backend="nvCOMP automatic; hardware engine not asserted",
        runtime_version=metadata.version("nvidia-libnvcomp-cu13"))
    n = args.chunk_kib * 1024
    count = args.mib * 1024 * 1024 // n
    codec = nvcomp.Codec(algorithm="Gzip", bitstream_kind=nvcomp.BitstreamKind.RAW,
                        device_id=args.device)
    for kind in ("mixed", "noise"):
        rng = random.Random(2306)
        original = [rng.randbytes(n if kind == "noise" else n // 2).ljust(n, b"\0")
                    for _ in range(count)]
        compressed = [gzip.compress(x, compresslevel=6, mtime=0) for x in original]
        log(event="corpus", kind=kind, chunks=count, chunk_bytes=n,
            input_bytes=sum(map(len, original)), compressed_bytes=sum(map(len, compressed)),
            sha256=hashlib.sha256(b"".join(original)).hexdigest())
        samples = {"cpu": [], "nvcomp_host_to_host": []}
        for iteration in range(7):
            for mode in (("cpu", "nvcomp_host_to_host") if iteration % 2 == 0
                         else ("nvcomp_host_to_host", "cpu")):
                start = time.perf_counter()
                if mode == "cpu":
                    output = [gzip.decompress(x) for x in compressed]
                else:
                    # Both inputs and final outputs are host bytes. Include GPU
                    # transfers, array import, allocation and Python overhead.
                    arrays = nvcomp.as_arrays(compressed)
                    decoded = codec.decode(arrays)
                    output = [bytes(x.cpu()) for x in decoded]
                elapsed = (time.perf_counter() - start) * 1000
                valid = output == original
                log(event="sample", corpus=kind, mode=mode, iteration=iteration,
                    warmup=iteration < 2, elapsed_ms=elapsed, validated=valid)
                if not valid:
                    raise RuntimeError(f"Byte mismatch: {kind} {mode}")
                if iteration >= 2:
                    samples[mode].append(elapsed)
                del output
                if mode != "cpu":
                    del decoded, arrays
        for mode, values in samples.items():
            log(event="summary", corpus=kind, mode=mode,
                median_ms=statistics.median(values), min_ms=min(values),
                max_ms=max(values), samples=len(values))
    log(event="complete", validated=True)

if __name__ == "__main__":
    main()
