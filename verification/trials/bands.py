#!/usr/bin/env python3
"""Repeat the Cirrus measurements with one band query and ten focus commands."""
import argparse
import hashlib
import json
from pathlib import Path
import statistics
import subprocess
import tempfile
import time

RANGES = [(100, 1500), (3000, 5000), (5000, 7500), (7500, 9500), (11000, 18500)]


def measure(wave, project, before, repeat, root):
    source = project / "Cirrus.wave"
    dry = project / "examples/Loop.wav"
    wet = root / "aligned.wav"

    def call(exe, *argv):
        run = subprocess.run([exe, *argv, "--json"], cwd=root, check=True,
                             capture_output=True, timeout=90)
        result = json.loads(run.stdout)
        assert not run.stderr and result["ok"] and not result.get("truncated")
        return result

    assert not call(wave, "render", source, "--input", dry, "--align", "--out", wet, "--fields", "faults")["faults"]

    def reference():
        def level(file):
            return call(before, "focus", file, "--low", str(lo), "--high", str(hi),
                        "--out", "band.wav", "--fields", "rms_dbfs")["rms_dbfs"]
        ref = []
        for lo, hi in RANGES:
            a, b = level(dry), level(wet)
            ref.append([a, b, b-a])
        return ref

    def bands():
        args = ",".join(f"{lo}..{hi}" for lo, hi in RANGES)
        batch = call(wave, "compare", dry, wet, "--bands", args, "--fields",
                     "bands.a.rms_dbfs,bands.b.rms_dbfs,bands.gain_db")
        return list(zip(*(batch["bands." + key] for key in ("a.rms_dbfs", "b.rms_dbfs", "gain_db"))))

    expected = reference()
    got = bands()
    assert len(expected) == len(got) == len(RANGES)
    peak = max(abs(a-b) for x, y in zip(expected, got) for a, b in zip(x, y))
    assert peak < 1e-9, peak
    calls = [(reference, expected), (bands, got)]
    costs = {fn.__name__: [] for fn, _ in calls}
    for i in range(repeat):
        for fn, result in calls if i % 2 == 0 else reversed(calls):
            start = time.perf_counter_ns()
            actual = fn()
            costs[fn.__name__].append((time.perf_counter_ns()-start) / 1e6)
            assert actual == result
    return dict(schema="wave.cirrus.v1", rate=48000, fft=4096, pairs=repeat,
                hashes={name: hashlib.sha256(path.read_bytes()).hexdigest() for name, path in
                        [("before", before), ("after", wave), ("source", source), ("dry", dry), ("wet", wet)]},
                columns=["low_hz", "high_hz", "a_dbfs", "b_dbfs", "gain_db"],
                data=[[*key, *levels] for key, levels in zip(RANGES, got)], max_error_db=peak,
                method="Alternating order after warmup. Ten focus runs vs one compare. Includes process startup, reading, filtering and writing intermediate clips.",
                median_ms={k: round(statistics.median(times), 3) for k, times in costs.items()})


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("cirrus", type=Path)
    p.add_argument("--wave", type=Path, required=True)
    p.add_argument("--before", type=Path, help="Earlier Wave binary for the ten focus calls.")
    p.add_argument("--repeat", type=int, default=7)
    args = p.parse_args()
    with tempfile.TemporaryDirectory() as temp:
        print(json.dumps(measure(args.wave.resolve(), args.cirrus.resolve(),
                                 (args.before or args.wave).resolve(), args.repeat, Path(temp)), indent=2))

