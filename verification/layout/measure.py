#!/usr/bin/env python3
"""Compare the same offline resize checks and individual WebKit launches."""
import argparse
from pathlib import Path
import hashlib
import json
import os
import statistics
import subprocess
import time

ROOT = Path(__file__).resolve().parents[2]
SIZES = [(640, 400), (900, 560), (1440, 900), (960, 680), (1600, 960), (800, 520)]


def measure(binary, repeat):
    env = dict(os.environ)
    env.pop("WAVE_ROOT", None)

    def runner(options):
        before = time.perf_counter()
        output = subprocess.check_output([binary, "snapshot", "examples/Parallax.wave", "--sizes", options],
                                         cwd=ROOT, env=env, timeout=30)
        if b"0 sizes flagged" not in output:
            raise RuntimeError(output[:256])
        return time.perf_counter() - before, len(output), int(output.split()[2])

    sizes = [f"{w}x{h}" for w, h in SIZES]
    runner(",".join(sizes))
    results = {"separate": [], "one_session": []}
    for i in range(repeat):
        for k in list(results)[::1 if i % 2 == 0 else -1]:
            cells = [runner(s) for s in (sizes if k == "separate" else [",".join(sizes)])]
            seconds, size, checks = map(sum, zip(*cells))
            results[k].append(dict(ms=round(seconds * 1000, 1), bytes=size, checked=checks))
    if len({r["checked"] for rows in results.values() for r in rows}) != 1:
        raise RuntimeError("Different control counts")
    medians = {k: statistics.median(r["ms"] for r in rows) for k, rows in results.items()}
    return dict(schema="wave.layouts.v1", wave_sha256=hashlib.sha256(binary.read_bytes()).hexdigest(),
                sizes=sizes, median_ms=medians, runs=results)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--wave", type=Path, default=ROOT / "target/release/wave")
    parser.add_argument("--repeat", type=int, default=5)
    args = parser.parse_args()
    print(json.dumps(measure(args.wave.resolve(strict=True), args.repeat), indent=2))
