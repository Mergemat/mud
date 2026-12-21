"""Measure generated stereo kernels, separating callbacks containing FFT hops."""

import argparse
from array import array
import hashlib
import json
import os
from pathlib import Path
import platform
import re
from statistics import median
import subprocess
import tempfile


HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
FLAGS = ["-std=c++17", "-O3", "-DNDEBUG", "-fno-math-errno", "-fno-trapping-math", "-ffp-contract=on"]

# The generated C++ header is the same one compiled into AU, VST3 and MUD's
# offline processor. An indirect call keeps the driver out of the hot path.
DRIVER = r"""
#include "kernel.hpp"
#include <chrono>
#include <cstdio>
#include <cstdlib>

using Clock = std::chrono::steady_clock;
static void render(mud::Kernel& kernel, float* l, float* r, int n, const float* p) {
    kernel.process(l, r, n, p);
}
int main(int argc, char** argv) {
    const int rate = std::atoi(argv[1]), block = std::atoi(argv[2]);
    const int count = std::atoi(argv[3]), automate = std::atoi(argv[4]);
    std::vector<float> p, q, l(block), r(block);
    for (int i = 5; i < argc; i += 2) {
        p.push_back(std::strtof(argv[i], nullptr));
        q.push_back(0.75f * p.back() + 0.25f * std::strtof(argv[i + 1], nullptr));
    }
    std::vector<std::uint64_t> ns(count);
    mud::Kernel k;
    k.prepare(rate);
    std::uint32_t seed = 43;
    auto random = [&] {
        seed = seed * 1664525u + 1013904223u;
        return (float(seed >> 8) - 8388608.f) * (0.45f / 8388608.f);
    };
    auto* volatile process = &render;
    // With count=0, return the full untimed preflight audio for exact comparison.
    const int warmup = std::max(64, (rate * 2 + block - 1) / block);
    for (int i = 0; i < warmup + count; ++i) {
        for (int j = 0; j < block; ++j) { l[j] = random(); r[j] = random(); }
        auto* params = (automate && (i & 1)) ? q.data() : p.data();
        const auto begin = Clock::now();
        process(k, l.data(), r.data(), block, params);
        const auto end = Clock::now();
        if (i >= warmup)
            ns[i - warmup] = std::chrono::duration_cast<std::chrono::nanoseconds>(end - begin).count();
        for (int j = 0; j < block; ++j)
            if (!std::isfinite(l[j]) || !std::isfinite(r[j])) return 2;
        if (count == 0) {
            std::fwrite(l.data(), sizeof(float), block, stdout);
            std::fwrite(r.data(), sizeof(float), block, stdout);
        }
    }
    if (k.faults) return 3;
    if (count) std::fwrite(ns.data(), sizeof(std::uint64_t), count, stdout);
    return std::ferror(stdout);
}
"""


def fixture(name, work, examples=ROOT / "tests/plugins", spread=False):
    if spread:
        if name == "BandCut":
            text = ('plugin BandCut "Wbct" {\n' + (examples / 'bandcut/Model.mud').read_text() + '\n' +
                    (examples / 'bandcut/Processor.mud').read_text() + '\n}\n')
        else:
            text = fixture(name, work, examples).read_text()
        text, count = re.subn(r'\bspectral (\d+) \{', r'spectral \1 spread {', text)
        if count != 1:
            raise ValueError(f"Unexpected number of spectral blocks in {name}")
        path = work / 'spread.mud'
        path.write_text(text)
        return path
    if name == "BandCut":
        return examples / "BandCut.mud"
    if name != "Stress":
        return HERE / f"{name}.mud"
    # Run BandCut's exact detector and state updates at the maximum transform size.
    source = examples / "bandcut"
    model = (source / "Model.mud").read_text()
    body = (source / "Processor.mud").read_text()
    if body.count("spectral 2048") != 1:
        raise ValueError("Update the Stress fixture to match BandCut's declaration")
    path = work / "Stress.mud"
    path.write_text('plugin Stress "QstR" {\n' + model + "\n" +
                    body.replace("spectral 2048", "spectral 8192") + "\n}\n")
    return path


def compile_case(mud, source, folder, cxx):
    subprocess.run([mud, "-q", "emit", source, "--out", folder], check=True)
    meta = json.loads((folder / "metadata.json").read_text())
    exe = folder / "probe"
    subprocess.run([cxx, *FLAGS, "-I", folder, "-x", "c++", "-", "-o", exe],
                   input=DRIVER, text=True, check=True)
    params = [str(p[key]) for p in meta["params"] for key in ("default", "max")]

    def measure(rate, block, iterations, automate):
        return subprocess.check_output([exe, str(rate), str(block), str(iterations),
                                        str(int(automate)), *params])

    def schedule(rate):
        # Ask each compiler for its actual steady path, including expansion.
        # Older baselines expose only the fixed slicing scheme below.
        result = subprocess.run([mud, "--json", "--full", "inspect", source, "--rate", str(rate)],
                                capture_output=True, text=True)
        if result.returncode:
            return None
        stages = json.loads(result.stdout).get("workload", {}).get("stages", [])
        return stages[0] if stages and "work_slots" in stages[0] else None

    measure.schedule = schedule
    measure.timing = meta.get("timing")
    measure.latency = meta["latency_samples"]
    measure.sliced = bool(meta.get("spectral_stages") and meta["spectral_stages"][0]["spread"])
    return meta["fft_size"], measure


def stats(raw, iterations, rate, block, hop, phases):
    times = array("Q", raw)
    if len(times) != iterations:
        raise RuntimeError("Incomplete timing data")
    warmup = max(64, (rate * 2 + block - 1) // block)
    # A slice at index P runs when sample P has just been consumed.
    active_by_start = [any((i - p) // hop != (i + block - p) // hop for p in phases)
                       for i in range(hop)]
    active = sorted(t for i, t in enumerate(times, warmup)
                    if active_by_start[i * block % hop])
    if not active:
        raise ValueError("Too few iterations to cover one FFT hop")
    ordered = sorted(times)

    def percentile(values, thousandths):
        return values[((len(values) - 1) * thousandths + 500) // 1000]

    return dict(mean_ns=sum(times) / iterations, p99_ns=percentile(ordered, 990),
                p999_ns=percentile(ordered, 999), max_ns=ordered[-1],
                active_p50_ns=percentile(active, 500), active_p99_ns=percentile(active, 990),
                active_callbacks=len(active), deadline_misses=sum(t * rate >= block * 10**9 for t in times))


def aligned_channels(raw, block, offset, count):
    if count < 1:
        raise ValueError("Preflight shorter than the alignment offset")
    stride = block * 4
    return [b"".join(raw[i:i + stride] for i in range(ch * stride, len(raw), 2 * stride))[
            offset * 4:(offset + count) * 4] for ch in range(2)]


def paired(name, runs, fft, rate, block, args):
    results = {key: [] for key in runs}
    warmup = max(64, (rate * 2 + block - 1) // block)
    delays, active = {}, {}
    for key, run in runs.items():
        if run.timing:
            scale = min(run.timing["max_expansion"], 4 if rate > 100000 else 2 if rate > 50000 else 1)
            size = fft * scale
            delays[key] = run.timing["fixed"] + run.timing["spectral"] * scale
            slices = 4 if size == 64 else 16 if size >= 8192 else 8
            phases = range(0, size//16 + 1, size//16//slices) if run.sliced else [0]
        else:
            size = fft
            delays[key] = run.latency
            phases = [j * (run.latency - fft) // 8 for j in range(9)]
        stage = run.schedule(rate)
        if stage:
            phases = [i * stage["slot_spacing_samples"] for i in range(stage["work_slots"])]
            active[key] = (stage["hop_samples"], phases)
        else:
            active[key] = (size // 4, phases)
    shifts = {key: delay - min(delays.values()) for key, delay in delays.items()}
    if "baseline" in runs:
        count = warmup * block - max(shifts.values())
        check = [aligned_channels(run(rate, block, 0, args.automate), block, shifts[key], count)
                 for key, run in runs.items()]
        if any(len(ch) != count * 4 for ch in check[0]) or check[0] != check[1]:
            raise ValueError(f"Preflight audio differs for {name} at {rate} Hz, block {block}")
    for repeat in range(args.repeat):
        for key in (reversed(runs) if repeat & 1 else runs):
            raw = runs[key](rate, block, args.iterations, args.automate)
            results[key].append(stats(raw, args.iterations, rate, block, *active[key]))
    summary = {}
    for key, rows in results.items():
        summary[key] = {metric: median(r[metric] for r in rows) for metric in rows[0]
                        if metric not in ("max_ns", "deadline_misses")}
        summary[key].update(max_ns=max(r["max_ns"] for r in rows),
                            deadline_misses=sum(r["deadline_misses"] for r in rows))
    return dict(name=name, rate=rate, block=block, fft=fft, deadline_ns=block * 1e9 / rate,
                warmup_blocks=warmup, latency_samples=delays, extra_latency=shifts, exact_preflight=True if "baseline" in runs else None,
                summary=summary, runs=results)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--mud", type=Path, default=ROOT / "target/release/mud")
    parser.add_argument("--baseline", type=Path, help="Earlier MUD binary for paired measurements")
    parser.add_argument("--spread", action="store_true",
                        help="Use the current compiler for both runs and compare automatic and explicit scheduling")
    parser.add_argument("--baseline-examples", type=Path, help="Earlier examples directory for BandCut and Stress")
    parser.add_argument("--cases", nargs="+", choices=("BandCut", "Identity", "Stress", "Complex", "Gain"),
                        default=["BandCut", "Identity", "Stress"])
    parser.add_argument("--rates", nargs="+", type=int, default=[48000, 192000])
    parser.add_argument("--blocks", nargs="+", type=int, default=[32])
    parser.add_argument("--iterations", type=int, default=32768)
    parser.add_argument("--repeat", type=int, default=4)
    parser.add_argument("--automate", action="store_true", help="Change every parameter on alternate blocks")
    parser.add_argument("--json", action="store_true")
    args = parser.parse_args()
    if not all(8000 <= r <= 192000 for r in args.rates) or not all(1 <= b <= 8192 for b in args.blocks):
        parser.error("Use sample rates 8000..192000 and block sizes 1..8192")
    if not 1 <= args.repeat <= 100 or not 1 <= args.iterations <= 2_000_000:
        parser.error("Use 1..100 repetitions and 1..2000000 iterations")
    cxx = os.environ.get("MUD_CXX", "clang++")
    if args.spread:
        if args.baseline or args.baseline_examples:
            parser.error("--spread compares two modes of the same compiler")
        args.baseline = args.mud
    binaries = {"baseline": args.baseline.resolve()} if args.baseline else {}
    binaries["current"] = args.mud.resolve()
    if args.baseline_examples and not args.baseline:
        parser.error("--baseline-examples requires --baseline")
    examples = {key: args.baseline_examples.resolve() if key=="baseline" and args.baseline_examples
                else ROOT / "tests/plugins" for key in binaries}
    versions = {key: dict(mud_sha256=hashlib.sha256(exe.read_bytes()).hexdigest(),
                          bandcut_sha256=hashlib.sha256((examples[key]/"bandcut/Processor.mud").read_bytes()).hexdigest())
                for key,exe in binaries.items()}
    rows = []
    with tempfile.TemporaryDirectory(prefix="mud-hop-") as tmp:
        for name in dict.fromkeys(args.cases):
            programs = {}
            fft = None
            work = Path(tmp) / name
            work.mkdir()
            for key, mud in binaries.items():
                path = work / key
                path.mkdir()
                source = fixture(name, path, examples[key], args.spread and key == "current")
                n, programs[key] = compile_case(mud, source, path / "product", cxx)
                if not n or (fft is not None and fft != n):
                    parser.error(f"Unexpected transform size for {name}")
                fft = n
            for rate in args.rates:
                for block in args.blocks:
                    rows.append(paired(name, programs, fft, rate, block, args))
    if args.json:
        print(json.dumps(dict(iterations=args.iterations, repeats=args.repeat, automated=args.automate,
                              platform=platform.machine(), flags=FLAGS, versions=versions, spread=args.spread,
                              compiler=subprocess.check_output([cxx, "--version"], text=True).splitlines()[0],
                              results=rows), allow_nan=False))
    else:
        print("case         Hz block version   mean_us   p99_us  p99.9_us   max_us  hop_p99_us   misses")
        for row in rows:
            for key, x in row["summary"].items():
                print(f"{row['name']:9} {row['rate']:6} {row['block']:5} {key:8}"
                      f" {x['mean_ns']/1000:8.3f} {x['p99_ns']/1000:8.2f} {x['p999_ns']/1000:9.2f}"
                      f" {x['max_ns']/1000:8.2f} {x['active_p99_ns']/1000:11.2f} {x['deadline_misses']:8}")


if __name__ == "__main__":
    main()
