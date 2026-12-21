#!/usr/bin/env python3
"""Time a prebuilt MUD CLI and its native kernels. See docs/BENCH.md."""

import argparse
import datetime
import hashlib
import itertools
import json
import math
import os
import platform
import re
import statistics
import subprocess
import sys
import tempfile
import time
from contextlib import contextmanager
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
REFERENCE = (48000, 128)
RATES = (44100, 48000, 96000, 192000)
BLOCKS = (32, 64, 128, 256, 512)
MATRIX = ("Parallax", "BandCut", "Ember")
PLUGINS = ("Parallax", "Trim", "BandCut", "Ember", "Filter", "Sideways", "Pulse", "Trace")
PERCENTILES = ("min", "p50", "p95", "p99", "p999", "max")


class MeasurementError(Exception):
    """Only fixed labels and validated values belong in a public error."""


def require(ok, message):
    if not ok:
        raise MeasurementError(message)


@contextmanager
def phase(label):
    try:
        yield
    except MeasurementError as exc:
        raise MeasurementError(f"{label}: {exc}") from exc
    except (OSError, subprocess.TimeoutExpired, TypeError, AttributeError, ValueError, KeyError) as exc:
        raise MeasurementError(f"{label}: {type(exc).__name__} collecting the CLI response") from exc


def number(value, label, minimum=0):
    require(type(value) in (float, int) and math.isfinite(value) and value >= minimum,
            f"invalid {label}")
    return value


def close(actual, expected, label):
    require(math.isclose(number(actual, label), expected, rel_tol=1e-9),
            f"inconsistent {label}")


def distribution(values):
    """Same rounded rank convention as MUD's distribution in src/verify.rs."""
    data = sorted(values)
    out = {"count": len(data), "min": data[0], "mean": statistics.mean(data), "max": data[-1]}
    for p in (50, 95, 99):
        out[f"p{p}"] = data[((len(data) - 1) * p + 50) // 100]
    return out


def validate_stats(row, key):
    stats = row[key]
    result = {k: number(stats[k], key) for k in (*PERCENTILES, "mean")}
    ordered = [result[k] for k in PERCENTILES]
    require(ordered == sorted(ordered) and 0 < result["mean"]
            and result["min"] <= result["mean"] <= result["max"], f"inconsistent {key}")
    return result


def sha256(path):
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        for chunk in iter(lambda: stream.read(1 << 20), b""):
            digest.update(chunk)
    return digest.hexdigest()


def probe(*cmd):
    try:
        p = subprocess.run(cmd, capture_output=True, text=True, cwd=ROOT, timeout=10)
        return p.stdout.splitlines()[0].strip() if p.returncode == 0 and p.stdout else ""
    except (OSError, subprocess.TimeoutExpired, UnicodeError):
        return ""


def load_average():
    try:
        return os.getloadavg()[0]
    except (AttributeError, OSError):
        return None


def environment(mud):
    version = re.fullmatch(r"mud ([\w.+-]+)", probe(mud, "--version"))
    require(version, "expected a prebuilt MUD CLI with --version")
    # Retain a tool version only. Raw diagnostics can include local paths.
    cc = probe(os.getenv("MUD_CXX", "clang++"), "--version")
    clang = re.search(r"(?:Apple )?[Cc]lang version [\d.]+", cc)
    gcc = re.search(r"(g\+\+|gcc).*?(\d+\.\d+(?:\.\d+)?)", cc)
    compiler = clang.group() if clang else (" ".join(gcc.groups()) if gcc else None)
    system = platform.system()
    cpu = ""
    if system == "Darwin":
        cpu = probe("sysctl", "-n", "machdep.cpu.brand_string")
    elif system == "Linux" and Path("/proc/cpuinfo").is_file():
        with open("/proc/cpuinfo", encoding="utf-8", errors="replace") as info:
            cpu = next((s.split(":", 1)[1].strip() for s in info if s.startswith("model name")
                        and ":" in s), "")
    return {
        "os": system, "os_version": platform.mac_ver()[0] or platform.release(),
        "arch": platform.machine(), "logical_cpus": os.cpu_count(),
        "cpu": cpu if re.fullmatch(r"[\w .()@+,-]{1,128}", cpu) else None,
        "cxx": compiler, "load_avg_1m_start": load_average(),
        "python": platform.python_version(), "mud_version": version.group(1),
        "mud_sha256": sha256(mud), "harness_sha256": sha256(Path(__file__)),
        "wall_timer_resolution_ns": time.get_clock_info("perf_counter").resolution * 1e9,
    }


def invoke(mud, env, command, name, *args):
    cmd = [str(mud), "--json", "--full", command, f"tests/plugins/{name}.mud", *map(str, args)]
    start = time.perf_counter_ns()
    process = subprocess.run(cmd, cwd=ROOT, env=env, capture_output=True, timeout=600)
    wall_ms = (time.perf_counter_ns() - start) / 1e6
    require(process.returncode == 0, f"{command} {name} exited {process.returncode}")
    data = json.loads(process.stdout)
    require(data.get("ok") is True and data.get("name") == name, f"invalid {command} result")
    return data, wall_ms


def render(call, name, seconds, dest, warm):
    rate, block = REFERENCE
    data, wall = call("render", name, "--rate", rate, "--block", block, "--signal", "noise",
                      "--seed", 43, "--amp", 0.45, "--seconds", seconds, "--out", dest)
    require(data["cache_hit"] is warm, f"unexpected render cache state for {name}")
    require(data["rate"] == rate and data["block"] == block
            and data["frames"] == rate * seconds, "unexpected render dimensions")
    require(data["faults"] == 0 and data["metrics"]["non_finite"] == 0,
            "invalid render samples")
    digest = data["kernel_hash"]
    require(re.fullmatch("[0-9a-f]{64}", digest), "invalid kernel hash")
    require(dest.stat().st_size >= 8 * data["frames"], "short stereo float WAV")
    timings = {
        "native_load": number(data["native_load_ms"], "native load"),
        "process": number(data["process_ms"], "render process"),
        "wall": wall,
    }
    return (digest, sha256(dest)), timings


def startup(call, name, work, args, result):
    # Discard one process launch before sampling repeated checks of the same file.
    call("check", name)
    for _ in range(args.checks):
        _, wall = call("check", name)
        result["check_wall_ms"].append(wall)
    for warm, label in ((False, "cold"), (True, "warm")):
        identity, timing = render(call, name, args.seconds, work / f"{name}-{label}.wav", warm)
        require(result.setdefault("kernel_hash", identity[0]) == identity[0],
                f"kernel changed for {name}")
        require(result.setdefault("wav_sha256", identity[1]) == identity[1],
                f"render changed for {name}")
        for metric, value in timing.items():
            result["render_ms"].setdefault(f"{label}_{metric}", []).append(value)


def benchmark(call, case, index, args, plugin):
    name, rate, block, automated = case
    # Historical throughput results count kernel time only, without wakeups.
    options = ["--unpaced", "--rate", rate, "--block", block, "--iterations", args.iterations]
    if automated:
        options.append("--automate")
    data, _ = call("bench", name, *options)
    require(data["rate"] == rate and data["block"] == block
            and data["iterations"] == args.iterations and data["automated"] is automated,
            "CLI measured the wrong callback conditions")
    require(data["faults"] == 0 and data["cache_hit"] is True
            and data["kernel_hash"] == plugin["kernel_hash"], "invalid kernel or cache miss")
    warmup = max(64, math.ceil(2 * rate / block))
    require(data["warmup_blocks"] == warmup, "unexpected warmup duration")
    times = validate_stats(data, "callback_ns")
    deadline = 1e9 * block / rate
    close(data["deadline_ns"], deadline, "deadline")
    close(data["ns_per_stereo_frame"], times["mean"] / block, "time per frame")
    close(data["realtime_x"], deadline / times["mean"], "real-time factor")
    for statistic in ("mean", "p999", "max"):
        close(data[f"{statistic}_budget_pct"], times[statistic] * 100 / deadline, statistic + " callback budget")
    misses = data["deadline_misses"]
    require(type(misses) is int and 0 <= misses <= args.iterations
            and (times["max"] >= deadline) == (misses > 0)
            and (times["min"] >= deadline) == (misses == args.iterations),
            "inconsistent deadline misses")
    row = {
        "repeat": index, "callback_ns": times,
        "ns_per_stereo_frame": data["ns_per_stereo_frame"], "realtime_x": data["realtime_x"],
        "mean_budget_pct": data["mean_budget_pct"],
        "p99_budget_pct": times["p99"] * 100 / deadline,
        "p999_budget_pct": times["p999"] * 100 / deadline,
        "max_budget_pct": times["max"] * 100 / deadline,
        "deadline_misses": misses, "warmup_blocks": warmup,
        "prepare_us": number(data["prepare_us"], "prepare time"),
        "native_load_ms": number(data["native_load_ms"], "load time"),
        "checksum": number(data["checksum"], "checksum", -math.inf),
    }
    if "compile_ns" in data:
        row["compile_ns"] = validate_stats(data, "compile_ns")
    return row


def medians(rows, fields):
    return {k: statistics.median(row[k] for row in rows) for k in fields}


def summarize(results, iterations):
    cells, reference, measured = [], [], []
    for (name, rate, block, automated), runs in results.items():
        require(all(r["checksum"] == runs[0]["checksum"] for r in runs),
                f"non-reproducible checksum for {name}")
        key = {"plugin": name, "rate": rate, "block": block, "automated": automated}
        med = medians(runs, ("ns_per_stereo_frame", "realtime_x", "mean_budget_pct",
                             "p99_budget_pct", "p999_budget_pct", "prepare_us"))
        med["callback_ns"] = medians([r["callback_ns"] for r in runs], (*PERCENTILES, "mean"))
        total = sum(r["deadline_misses"] for r in runs)
        high = max(r["max_budget_pct"] for r in runs)
        cell = {**key, "deadline_ns": block * 1e9 / rate, "median_of_runs": med,
                "max_budget_pct": high, "deadline_misses": total}
        if (rate, block) == REFERENCE:
            reference.append(cell)
        cells.append({**cell, "runs": runs})
        measured.extend({**key, **r} for r in runs)
    worst = {}
    for field in ("ns_per_stereo_frame", "mean_budget_pct", "p99_budget_pct", "p999_budget_pct", "max_budget_pct"):
        row = max(measured, key=lambda r: r[field])
        worst[field] = {k: row[k] for k in ("plugin", "rate", "block", "automated", "repeat")}
        worst[field]["value"] = row[field]
    misses = sum(r["deadline_misses"] for r in measured)
    summary = {
        "cells": len(cells), "bench_runs": len(measured),
        "timed_callbacks": len(measured) * iterations,
        "timed_stereo_frames": sum(r["block"] * iterations for r in measured),
        "faults": 0, "deadline_misses": misses, "all_deadlines_met": misses == 0,
        "runs_p999_at_or_above_deadline": sum(r["p999_budget_pct"] >= 100 for r in measured),
        "runs_p99_at_or_above_deadline": sum(r["p99_budget_pct"] >= 100 for r in measured),
        "worst_run": worst, "reference": reference,
    }
    return summary, cells


def measure(args):
    start = time.perf_counter_ns()
    stamp = datetime.datetime.now(datetime.timezone.utc).isoformat(timespec="seconds")
    with phase("environment"):
        env = environment(args.mud)
    names = PLUGINS[:2] if args.smoke else PLUGINS
    grid = [REFERENCE] if args.smoke else list(itertools.product(RATES, BLOCKS))
    samples = {name: {"check_wall_ms": [], "render_ms": {}} for name in names}
    results = {(name, rate, block, auto): [] for name in names
               for rate, block in (grid if name in MATRIX else [REFERENCE])
               for auto in ((False,) if name == 'Trace' else (False, True))}
    for index in range(1, args.repeat + 1):
        with tempfile.TemporaryDirectory(prefix="mud-bench-") as tmp:
            work = Path(tmp)
            run_env = dict(os.environ, MUD_CACHE=str(work / "cache"))

            def call(*params):
                return invoke(args.mud, run_env, *params)

            for name in names:
                with phase(f"pass {index} {name} startup"):
                    startup(call, name, work, args, samples[name])
            # Reverse alternate passes to spread early/late load across modes.
            for case in results if index % 2 else reversed(results):
                label = "{} {} Hz block {} automated={}".format(*case)
                with phase(f"pass {index} {label}"):
                    row = benchmark(call, case, index, args, samples[case[0]])
                    results[case].append(row)
    env["load_avg_1m_end"] = load_average()
    require(env["mud_sha256"] == sha256(args.mud), "MUD executable changed during measurement")
    for name, sample in samples.items():
        sample["check_wall_ms"] = distribution(sample["check_wall_ms"])
        sample["render_ms"] = {k: distribution(v) for k, v in sample["render_ms"].items()}
        rows = results[(name, *REFERENCE, False)]
        compile_stats = [r["compile_ns"] for r in rows if "compile_ns" in r]
        require(len(compile_stats) in (0, len(rows)), "inconsistent compiler timing support")
        sample["median_run_compile_ns"] = (
            medians(compile_stats, (*PERCENTILES, "mean")) if compile_stats else None)
    summary, cells = summarize(results, args.iterations)
    return {
        "schema": "mud.performance.v2", "ok": True, "started_utc": stamp,
        "elapsed_s": (time.perf_counter_ns() - start) / 1e9, "environment": env,
        "config": {
            "smoke": args.smoke, "iterations": args.iterations, "repeat": args.repeat, "realtime": False,
            "matrix_plugins": [n for n in names if n in MATRIX], "rates": sorted({r for r, _ in grid}),
            "blocks": sorted({b for _, b in grid}), "reference_plugins": names,
            "reference_rate": REFERENCE[0], "reference_block": REFERENCE[1],
            "checks_per_repeat": args.checks, "render_seconds": args.seconds,
            "signal": "noise", "seed": 43, "amplitude": 0.45,
        },
        "summary": summary, "plugins": samples, "cells": cells,
    }


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--mud", type=Path, default=ROOT / "target/release/mud",
                   help="path to the release executable (default: target/release/mud)")
    p.add_argument("--iterations", type=int, help="timed callbacks per run (default: 20000)")
    p.add_argument("--repeat", type=int, help="complete passes (default: 3)")
    p.add_argument("--smoke", action="store_true",
                   help="Parallax and Trim at 48 kHz / 128, default 64 callbacks and one pass")
    p.add_argument("--fail-on-miss", action="store_true",
                   help="return status 1 after publishing a report with deadline misses")
    args = p.parse_args()
    args.mud = args.mud.resolve()
    if not args.mud.is_file() or not os.access(args.mud, os.X_OK):
        p.error("provide an executable release binary with --mud")
    if args.mud == (ROOT / "mud").resolve():
        p.error("pass the prebuilt release binary, the launcher may trigger a build")
    if args.iterations is None:
        args.iterations = 64 if args.smoke else 20000
    if args.repeat is None:
        args.repeat = 1 if args.smoke else 3
    args.checks = 2 if args.smoke else 7
    args.seconds = 0.5 if args.smoke else 2
    limit = min(2_000_000, 1_000_000_000 // (REFERENCE[1] if args.smoke else max(BLOCKS)))
    if not 10 <= args.iterations <= limit:
        p.error(f"--iterations must be 10..{limit} for the chosen block sizes")
    if args.repeat <= 0:
        p.error("--repeat must be positive")
    try:
        report = measure(args)
        print(json.dumps(report, indent=2, allow_nan=False))
        return int(args.fail_on_miss and not report["summary"]["all_deadlines_met"])
    except MeasurementError as exc:
        reason = str(exc)
    except (OSError, subprocess.TimeoutExpired, TypeError, AttributeError, ValueError, KeyError) as exc:
        reason = f"{type(exc).__name__} while collecting benchmark data"
    print(json.dumps({"ok": False, "error": reason}), file=sys.stderr)
    return 2


if __name__ == "__main__":
    sys.exit(main())
