#!/usr/bin/env python3
"""Measure packaged DSP, editor transport, and snapshot coverage on macOS."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import shutil
from statistics import median
import subprocess
import sys

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
CACHE = (ROOT / ".tools/hostperf").resolve()
PRODUCTS = CACHE / "products"
RAW = CACHE / "timings.json"
REPORT = ROOT / "reports/editors.json"
FORMATS = ("vst3", "au")
RATES = (48000, 192000)
MODES = ("closed", "stock", "listeners")
sys.path.insert(0, str(ROOT))
from host import check


def collect(reps, seconds, meters=False, pressure=False, trace=False):
    tools = ROOT / ".tools"
    mud = shutil.which("mud")
    if platform.system() != "Darwin" or not mud or not (tools / "JUCE/CMakeLists.txt").is_file():
        raise SystemExit("Use macOS, the installed mud CLI and a provisioned checkout.")
    for d in ("tmp", "modules", "toolchain", "products", "cache", "stage"):
        (CACHE / d).mkdir(parents=True, exist_ok=True)
    # Use the provisioned dependencies with a separate native object cache.
    # Current CLIs check both paths in MUD_TOOLS_DIR before invoking CMake.
    for name in ("JUCE", "py"):
        sdk = CACHE / "toolchain" / name
        if not sdk.exists() and not sdk.is_symlink():
            sdk.symlink_to((tools / name).resolve(strict=True), target_is_directory=True)
    env = {key: value for key, value in os.environ.items() if not key.startswith("MUD_")}
    if (meters or pressure or trace) and "MUD_ROOT" in os.environ:
        env["MUD_ROOT"] = str(Path(os.environ["MUD_ROOT"]).resolve())
    env.update(MUD_TOOLS_DIR=str(CACHE / "toolchain"), MUD_CACHE=str(CACHE / "cache"),
               MUD_JUCE_DIR=str(tools / "JUCE"), MUD_JOBS="4", TMPDIR=str(CACHE / "tmp")+"/",
               CLANG_MODULE_CACHE_PATH=str(CACHE / "modules"), PYTHONDONTWRITEBYTECODE="1",
               PATH=str(tools / "py/bin") + os.pathsep + env["PATH"])

    def run(*argv, request=None):
        child = subprocess.run(argv, input=None if request is None else json.dumps(request)+"\n",
                               text=True, capture_output=True, cwd=CACHE, env=env, timeout=600)
        if child.returncode:
            raise SystemExit(f"{Path(argv[0]).name} failed\n{child.stdout[-1600:]}\n{child.stderr[-1800:]}")
        return child.stdout.strip()

    def cli(*argv):
        return json.loads(run(mud, *argv, "--json", "--full"))

    obj = CACHE / "obj"
    run("cmake", "-S", HERE / "editors", "-B", obj, "-G", "Ninja", "-DCMAKE_BUILD_TYPE=Release",
        "-DCMAKE_OSX_DEPLOYMENT_TARGET=12.0", f"-DJUCE_DIR={tools / 'JUCE'}",
        f"-DCMAKE_MAKE_PROGRAM={tools / 'py/bin/ninja'}")
    run("cmake", "--build", obj, "--parallel", "3")
    raw = dict(repetitions=reps, seconds=seconds, runs=[], products={},
               machine=dict(cpu=run("sysctl", "-n", "machdep.cpu.brand_string"), logical_cpus=os.cpu_count(),
                            macos=platform.mac_ver()[0], arch=platform.machine(), mud=run(mud, "--version"),
                            clang=run("clang", "--version").splitlines()[0],
                            mud_sha256=hashlib.sha256(Path(mud).read_bytes()).hexdigest()))
    jobs, checks = [], {}
    sources = [ROOT / "tests/plugins/Parallax.mud", ROOT / "tests/plugins/BandCut.mud"]
    if trace:
        sources = [ROOT / "tests/plugins/Trace.mud"]
    elif meters:
        sources = [HERE / "editors/MeterProbe.mud"]
    elif pressure:
        sources = [ROOT / "tests/plugins/BandCut.mud"]
    for source in sources:
        name = source.stem
        stage = CACHE / "stage" / name
        cli("emit", source, "--out", stage)
        cli("build", source, "--out", PRODUCTS)
        metadata = json.loads((stage / "metadata.json").read_text())
        controls = metadata["params"][0] if not trace else {"id": None}
        raw["products"][name] = dict(kernel=metadata["kernel_hash"], view=metadata["editor_hash"],
                                     parameter=controls["id"], latency=metadata["latency_samples"])
        for fmt in FORMATS:
            spec, receipt = check.product(PRODUCTS, fmt, name, metadata["code"], check.fingerprint(stage))
            check.check_exports(spec["binary"], spec.get("factory"))
            if not receipt:
                raise SystemExit("Signed build receipt did not match")
            native = {key: metadata[key] for key in ("name", "params", "latency_samples", "code")}
            if meters or trace:
                kind = "trace" if trace else "meters"
                request = dict(**spec, **native, bpm=120, **{kind: True})
                result = json.loads(run(obj / "mud-editor-cpu", request=request))
                if not result["ok"] or not result[kind]:
                    raise SystemExit(f"{fmt} did not exercise the {kind} editor")
                checks[fmt] = result[kind]
                continue
            if pressure:
                checks[fmt] = {}
                for mode in ("normal", "slow", "high_rate", "stalled"):
                    request = dict(**spec, **native, bpm=120, pressure=mode,
                                   control=str(obj / "liballocation-control.so"))
                    result = json.loads(run(obj / "mud-editor-cpu", request=request))
                    if not result["ok"] or not result["pressure"]:
                        raise SystemExit(f"{fmt} did not exercise the {mode} listener")
                    checks[fmt][mode] = result["pressure"]
                continue
            for hz in RATES:
                jobs.append((fmt, dict(**spec, **native, bpm=120, sample_rate=hz, duration=seconds,
                                      control=str(obj / "liballocation-control.so"))))
    if meters or pressure or trace:
        return checks
    for trial in range(reps):
        for fmt, job in jobs[::(-1 if trial % 2 else 1)]:
            name, hz = job["name"], job["sample_rate"]
            print(f"{trial+1}/{reps}  {name} {fmt} {hz} Hz", file=sys.stderr, flush=True)
            request = dict(job, rotate=trial % 3, floor=name=="Parallax" and fmt=="vst3",
                           stress=trial==0 and hz==192000)
            load = os.getloadavg()[0]
            value = json.loads(run(obj / "mud-editor-cpu", request=request))
            if not value["ok"] or value["stock"]["stock_spectrum"] != (name == "BandCut"):
                raise SystemExit("Unexpected packaged view or capture demand")
            raw["runs"].append(dict(name=name, fmt=fmt, hz=hz, trial=trial, load1=load, result=value))
            output = CACHE / "smoke-raw.json" if reps == 1 else RAW
            output.write_text(json.dumps(raw, indent=2) + "\n")
    return raw


def counts(rows):
    keys = ("blocks", "alloc", "over", "late")
    if "started_late" in rows[0]:
        keys += ("started_late", "crossed")
        for r in rows:
            if not (0 <= r["started_late"] <= r["late"] <= r["blocks"] and
                    r["started_late"] + r["crossed"] == r["late"] and
                    0 <= r["longest_late_streak"] <= r["late"] and
                    0 <= r["p99_start_us"] <= r["max_start_us"] and
                    (r["max_finish_late_us"] > 0) == (r["late"] > 0)):
                raise ValueError("Inconsistent host scheduling counters")
    return {k: sum(r[k] for r in rows) for k in keys}


def cost(rows):
    # Medians across runs for rates, maximum observed latency, total event counts.
    values = {key: round(median(r[key] for r in rows), 3) for key in ("callback", "worker", "host", "p99")}
    values.update(max=round(max(r["max"] for r in rows), 3), **counts(rows))
    if "started_late" in rows[0]:
        values["p99_start_us"] = round(median(r["p99_start_us"] for r in rows), 3)
        for key in ("max_start_us", "max_finish_late_us", "longest_late_streak"):
            values[key] = round(max(r[key] for r in rows), 3)
    if "states" in rows[0]:
        values["states"] = sum(r["states"] for r in rows)
    return values


def coverage(rows, latency_sum):
    total = sum(r["blocks"]*128 for r in rows) - latency_sum
    combined = {key: sum(r[key] for r in rows)
                for key in ("snapshots", "compared", "uncovered", "gaps", "resets")}
    return dict(**combined, coverage_pct=round(100*(1-combined["uncovered"]/total), 3),
                longest=max(r["longest"] for r in rows), max_tail=max(r["tail"] for r in rows))


def summarize(raw):
    runs, reps = raw["runs"], raw["repetitions"]
    cases, stalls = [], []
    for name, product in raw["products"].items():
        for fmt in FORMATS:
            for hz in RATES:
                rows = [r["result"] for r in runs if (r["name"], r["fmt"], r["hz"]) == (name,fmt,hz)]
                if len(rows) != reps or not all(r["ok"] and r["stock"]["states"] > 0 for r in rows):
                    raise SystemExit(f"Incomplete runs for {name} {fmt} {hz}")
                case = dict(plugin=name, format=fmt, hz=hz, stock_spectrum=rows[0]["stock"]["stock_spectrum"])
                for mode in MODES:
                    case[mode] = cost([r[mode] for r in rows])
                case["history"] = coverage([r["listeners"] for r in rows], product["latency"] * reps)
                cases.append(case)
                if hz == 192000:
                    row = next(r["stalled"] for r in rows if "stalled" in r)
                    stalls.append(dict(plugin=name, format=fmt, held=row["held"], cost=cost([row]),
                                       history=coverage([row], product["latency"])))
    loads = [r["load1"] for r in runs]
    normal = [r["result"][mode] for r in runs for mode in MODES]
    live = [r["result"]["listeners"] for r in runs]
    floor = {str(hz): cost([r["result"]["floor"] for r in runs if r["hz"]==hz and "floor" in r["result"]])
             for hz in RATES}
    history = {}
    for hz in RATES:
        group = [r["result"] for r in runs if r["hz"] == hz]
        history[str(hz)] = coverage([r["listeners"] for r in group], sum(r["latency_samples"] for r in group))
    return dict(
        command="python3 -B verification/host/editors.py",
        environment=dict(**raw["machine"], load1_min=round(min(loads),2), load1_max=round(max(loads),2)),
        method=dict(repeats=reps, seconds_per_mode=raw["seconds"], block=128, channels=2,
                    input="Two stereo tones and seeded noise. First parameter at 0.625 normalized. 128 warm-up blocks.",
                    order="Rotate closed, stock, listeners. Local AUv2 and VST3 in separate processes.",
                    callback="Elapsed processBlock time as percent of nominal audio duration. Includes preemption.",
                    cpu="worker and host are CPU percent of one core. Host includes driver and worker, excludes WebKit child processes and GPU.",
                    statistics="Median percentages and per-run p99 in us. max is worst us. Counts are summed.",
                    events="over counts calls longer than a block. late counts scheduled finishes beyond the deadline.",
                    pacing="started_late entered after the scheduled finish. crossed entered by the deadline but finished late. "
                           "Start offset includes worker scheduling and setup. Streaks can share a cause.",
                    allocations="alloc counts calling-thread C++ new, new[] and aligned new. Three positive controls in a loaded module per process. Excludes C heaps.",
                    history="All four lanes compared bitwise. compared counts frames including overlaps. Coverage excludes initial latency. resets excludes the first snapshot.",
                    limits="Hidden window. Normal scheduling. Shared machine with concurrent work. No audio device, desktop interaction or global AU registration."),
        products=raw["products"],
        normal=dict(**counts(normal), exact_history_samples=4*sum(r["compared"] for r in live),
                    matched_pcm=True, coverage=history),
        clock_floor=floor, cases=cases, forced_stall_ms=240, forced_stalls=stalls)


def comparison(current, previous):
    """Keep the previous conditions, coverage and CPU rates for the matching cases."""
    keys = ("repeats", "seconds_per_mode", "block")
    if any(current["method"][k] != previous["method"][k] for k in keys):
        raise SystemExit("Choose a baseline with matching repeats, duration and block")
    before = {(c["plugin"], c["format"], c["hz"]): c for c in previous["cases"]}
    entries = {}
    for case in current["cases"]:
        name, fmt, hz = case["plugin"], case["format"], case["hz"]
        old = before[name, fmt, hz]
        entry = {mode: {k: old[mode][k] for k in ("callback", "worker", "host")} for mode in MODES}
        entry["coverage_pct"] = old["history"]["coverage_pct"]
        entry["coverage_delta_pp"] = round(case["history"]["coverage_pct"] - entry["coverage_pct"], 3)
        entries[f"{name}/{fmt}/{hz}"] = entry
    return dict(environment=previous["environment"], products=previous["products"], normal=previous["normal"],
                same_kernels=all(p["kernel"] == previous["products"][name]["kernel"]
                                 for name, p in current["products"].items()),
                **entries)


def save(report, target):
    # Keep each measured set on one line for readable diffs and small artifacts.
    compact = lambda x: json.dumps(x, ensure_ascii=False, allow_nan=False)
    lines = ["{"]
    for key, value in report.items():
        prefix = "  " + compact(key) + ": "
        if isinstance(value, list):
            lines.append(prefix + "[")
            for item in value:
                lines.append("    " + compact(item) + ",")
            lines[-1] = lines[-1][:-1]
            lines.append("  ],")
        elif isinstance(value, dict):
            lines.append(prefix + "{")
            for name, item in value.items():
                lines.append("    " + compact(name) + ": " + compact(item) + ",")
            lines[-1] = lines[-1][:-1]
            lines.append("  },")
        else:
            lines.append(prefix + compact(value) + ",")
    lines[-1] = lines[-1][:-1]
    text = "\n".join([*lines, "}", ""])
    if json.loads(text) != report:
        raise SystemExit("Could not serialize benchmark report")
    target.write_text(text)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    checks = parser.add_mutually_exclusive_group()
    checks.add_argument("--trace", action="store_true", help="Check Trace measurements, Hold and Clear in both hosts")
    checks.add_argument("--meters", action="store_true", help="Verify metering in fresh packages, without timing")
    checks.add_argument("--backpressure", action="store_true", help="Check how native editors handle slow listeners")
    parser.add_argument("--quick", action="store_true", help="Run one short trial and keep results in scratch")
    parser.add_argument("--summarize", action="store_true", help="Rebuild the report from the last complete run")
    parser.add_argument("--baseline", type=Path, help="Include matching results from a previous report")
    args = parser.parse_args()
    CACHE.mkdir(parents=True, exist_ok=True)
    with check.locked(CACHE / "test.lock"):
        if args.meters or args.backpressure or args.trace:
            print(json.dumps(collect(0, 0, meters=args.meters, pressure=args.backpressure, trace=args.trace), indent=2))
            return
        if args.summarize:
            raw = json.loads((CACHE / "smoke-raw.json" if args.quick else RAW).read_text())
        else:
            raw = collect(1, 0.8) if args.quick else collect(3, 1.6)
        report = summarize(raw)
        if args.baseline:
            report["baseline"] = comparison(report, json.loads(args.baseline.read_text()))
        target = CACHE / "smoke.json" if args.quick else REPORT
        save(report, target)
    print(json.dumps(report["normal"]))
    print(target)
    if report["normal"]["alloc"] or any(r["cost"]["alloc"] for r in report["forced_stalls"]):
        raise SystemExit("C++ allocation observed during packaged processBlock")


if __name__ == "__main__":
    main()
