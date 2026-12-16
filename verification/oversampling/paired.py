#!/usr/bin/env python3
"""Check the ARM64 FIR against the scalar implementation in paired callbacks."""
import argparse
import array
import hashlib
import json
from pathlib import Path
import platform
import statistics
import subprocess
import tempfile


HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
GUARD = "#if defined(__clang__) && defined(__aarch64__) && defined(__ARM_NEON)"
CASES = ["Cubic2", "Cubic4", "Ember", "Probe2", "Probe4"]


def stats(times):
    s = sorted(times)
    return dict(mean_ns=round(statistics.mean(s), 2), p50_ns=statistics.median(s),
                p99_ns=s[(len(s)*99-1)//100], p999_ns=s[(len(s)*999-1)//1000], max_ns=s[-1])


def source(name, work):
    if name == "Ember":
        return ROOT / "examples" / "Ember.wave"
    text = ((HERE / "Probe.wave").read_text() if name.startswith("Probe") else
            'plugin Cubic "Cubi" {process { let x=clamp(input,-1,1); output=x-(x*x*x)*0.33333333; }}')
    path = work / "Input.wave"
    path.write_text(text.replace("{", "{oversample " + name[-1] + ";", 1))
    return path


def pair(case, args, flags, work):
    new, old = work / "new", work / "old"
    plugin = source(case, work)
    subprocess.run([args.wave, "-q", "emit", plugin, "--out", new], check=True)
    meta = json.loads((new / "metadata.json").read_bytes())
    kernel = (new / "kernel.hpp").read_text()
    if kernel.count(GUARD) != 1:
        raise ValueError("Expected exactly one ARM64 oversampling switch")
    start = kernel.index(GUARD)
    fallback = kernel.index("#else\n", start) + len("#else\n")
    end = kernel.index("#endif\n", fallback)
    before = kernel[:start] + kernel[fallback:end] + kernel[end+len("#endif\n"):]
    if args.baseline:
        subprocess.run([args.baseline, "-q", "emit", plugin, "--out", old], check=True)
        if (old / "kernel.hpp").read_text() != before:
            raise ValueError(f"Unrelated kernel changes in {case}. Omit --baseline to isolate FIR.")
    else:
        old.mkdir()
        (old / "kernel.hpp").write_text(before)
    exe = work / "paired"
    subprocess.run([args.cxx, *flags, "-I", work, HERE / "paired.cpp", "-o", exe], check=True)
    params = [str(p[k]) for p in meta["params"] for k in ("default", "max")]

    def invoke(block, iterations, alternate=False):
        return subprocess.check_output([exe, str(args.rate), str(block), str(iterations), str(int(alternate)),
                                        str(len(meta["observations"])), *params])
    check = json.loads(invoke(1, 0))
    timings = []
    if not args.sanitize and not args.verify:
        for block in args.blocks:
            for alternate in ([False, True] if params else [False]):
                trials = []
                for _ in range(args.repeat):
                    samples = array.array("Q", invoke(block, args.iterations, alternate))
                    if len(samples) != 2 * args.iterations:
                        raise ValueError("Missing timing samples")
                    a, b = stats(samples[::2]), stats(samples[1::2])
                    trials.append(dict(scalar=a, vector=b))
                summary = {k: {m: statistics.median(t[k][m] for t in trials) for m in trials[0][k]}
                           for k in ("scalar", "vector")}
                reduction = 100 * (1 - summary["vector"]["mean_ns"] / summary["scalar"]["mean_ns"])
                timings.append(dict(block=block, automate=alternate, **summary,
                                    mean_reduction_percent=round(reduction, 2), runs=trials))
    return dict(name=case, oversample=meta["oversample"], latency_samples=meta["latency_samples"],
                kernel_sha256=hashlib.sha256(kernel.encode()).hexdigest(), preflight=check, timings=timings)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--wave", type=Path, default=ROOT / "target/release/wave")
    p.add_argument("--baseline", type=Path, help="Optional prior compiler for exact fallback verification")
    p.add_argument("--cxx", default="clang++")
    p.add_argument("--cases", nargs="+", default=CASES, choices=CASES)
    p.add_argument("--blocks", type=int, nargs="+", default=[32, 128])
    p.add_argument("--rate", type=int, default=48000)
    p.add_argument("--contract", choices=["on", "off"], default="on")
    p.add_argument("--iterations", type=int, default=8192)
    p.add_argument("--repeat", type=int, default=5)
    p.add_argument("--sanitize", action="store_true")
    p.add_argument("--verify", action="store_true")
    args = p.parse_args()
    if not 1 <= args.iterations <= 2_000_000 or not 1 <= args.repeat <= 100:
        p.error("use 1..2000000 iterations and 1..100 repetitions")
    if any(not 1 <= b <= 2048 for b in args.blocks) or not 8000 <= args.rate <= 192000:
        p.error("use 1..2048 frames, 8000..192000 Hz")
    compiler = subprocess.check_output([args.cxx, "--version"], text=True).splitlines()[0]
    if platform.machine().lower() not in ("aarch64", "arm64") or "clang" not in compiler.lower():
        p.error("This paired comparison needs a native ARM64 target with Clang.")
    flags = ["-std=c++17", "-O3", "-DNDEBUG", "-fno-math-errno", "-fno-trapping-math",
             "-ffp-contract=" + args.contract, "-Wall", "-Wextra", "-Werror", "-pedantic-errors"]
    if args.sanitize:
        flags.extend(["-O1", "-fsanitize=address,undefined,float-cast-overflow", "-fno-sanitize-recover=all"])
    result = dict(compiler=compiler, arch=platform.machine(), flags=flags, sample_rate=args.rate,
                  iterations=args.iterations, repeat=args.repeat, warmup=256, prior_kernel_match=bool(args.baseline),
                  timing="Alternate order on each pair. Median of run means and percentiles in ns.",
                  rows=[])
    for name in args.cases:
        with tempfile.TemporaryDirectory() as tmp:
            result["rows"].append(pair(name, args, flags, Path(tmp)))
    print(json.dumps(result, allow_nan=False, indent=2))
