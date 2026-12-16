#!/usr/bin/env python3
"""Run independent DSP references and retain a compact, path-free summary."""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]


def require(value, reason):
    if not value:
        raise ValueError(reason)


def summarize(report):
    rows = report["checks"]
    require(report["ok"] and not report["errors"] and not report["failures"] and rows,
            "Reference test failed")
    worst = {}
    exact = 0
    for row in rows:
        name, rate = row["test"], row["rate"]
        error, threshold = row["max_abs_error"], row["tolerance"]
        require(0 <= error <= threshold, (name, rate, row))
        exact += (threshold == 0)
        ratio = error / threshold if threshold else 0
        if name not in worst or ratio > worst[name]["fraction"]:
            worst[name] = dict(fraction=ratio, quantity=row["quantity"], rate=rate,
                               error=error, tolerance=threshold)
    return dict(tests=report.get("tests_run", report.get("tests")), rates=report["rates"],
                comparisons=len(rows), exact_required=exact, values=sum(r["count"] for r in rows),
                closest_to_limit=worst)


def run(binary):
    def digest():
        return hashlib.sha256(binary.read_bytes()).hexdigest()

    def suite(script):
        return json.loads(subprocess.check_output([
            sys.executable, "-B", "verification/" + script, "--wave", binary, "--json"
        ], cwd=ROOT, timeout=600))

    before = digest()
    numeric = summarize(suite("numeric/run.py"))
    spectral = summarize(suite("spectral/run.py"))
    fir = suite("oversampling/run.py")
    require(fir["ok"] and fir["callback"] and fir["mode"] == "native", "Oversampling reference")
    spread = suite("spectral/spread.py")
    require(spread["ok"] and spread["cpp_heap_operations"] == 0, "Incremental spectrum")
    require(before == digest(), "CLI changed while checking")
    return dict(ok=True, wave_sha256=before, numeric=numeric, spectral=spectral,
                oversampling={k: fir[k] for k in ["fft", "bins", "renders", "peak", "drive", "summary"]},
                spread=spread)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--wave", type=Path, default=ROOT / "target/release/wave")
    print(json.dumps(run(parser.parse_args().wave.resolve()), indent=2, allow_nan=False))
