#!/usr/bin/env python3
"""Measure many packaged effects on one host thread. Uses only process-local AUs."""
import argparse
from collections import defaultdict
import hashlib
import json
import math
from pathlib import Path
import platform
import subprocess
import sys
import tempfile

import run as host

ORDER = ("BandCut", "Ember", "Parallax", "Pulse", "Trace")
TEMPO = 96


def require(condition, reason):
    if not condition:
        raise ValueError(reason)


def setup(args):
    release = json.loads((host.ROOT / "reports/validation.json").read_text())
    digest = hashlib.sha256(args.mud.read_bytes()).hexdigest()
    require(digest == release["mud_sha256"], "MUD does not match release report")
    stages = {}
    for kind in ["vst3", "au"]:
        stages[kind] = []
        for effect in ORDER:
            code, latency, _ = host.PRODUCTS[effect]
            target = host.target(argparse.Namespace(dist=args.dist, plugin=effect, local_au=True, code=code), kind)
            expected = release["products"][effect]["sha256"]
            require(target["sha256"] == expected[kind], f"Different {kind} for {effect}")
            kernel = host.mud(args, "inspect", f"tests/plugins/{effect}.mud")["kernel_hash"]
            require(kernel == expected["kernel"], f"Source for {effect} changed")
            stages[kind].append(dict(**target, name=effect, latency=latency))
    return digest, stages


def render(args, directory, rate, count, seconds, first=None):
    # Different amplitudes mean a shared state or shared output cannot pass by coincidence.
    for lane in range(count):
        src = directory / f"input-{lane}.wav"
        host.mud(args, "render", "generate", "demo", "--seconds", str(seconds), "--rate", str(rate),
                  "--amp", str(0.5 - lane * 0.04), "--out", src)
        for stage, name in enumerate(ORDER):
            output = directory / (f"final-{lane}.wav" if stage == len(ORDER) - 1 else f"{name}-{lane}.wav")
            source = first if first is not None and stage == 0 else f"tests/plugins/{name}.mud"
            result = host.mud(args, "render", source, "--input", src, "--out", output,
                               "--block", "127", "--bpm", str(TEMPO))
            require((result["frames"], result["rate"], result["faults"]) == (rate * seconds, rate, 0),
                    f"Reference failed: {name}")
            if stage > 1:
                src.unlink()
            src = output


def at_rate(stages, rate):
    # BandCut is the sole spectral stage in this fixed fixture chain.
    scale = 4 if rate > 100000 else 2 if rate > 50000 else 1
    return [dict(stage, latency=stage["latency"] * scale if i == 0 else stage["latency"])
            for i, stage in enumerate(stages)]


def time_graph(directory, params):
    config = directory / "job.json"
    config.write_text(json.dumps(params))
    csv = directory / "durations.csv"
    csv.unlink(missing_ok=True)
    call = subprocess.run([host.PROBE, config], capture_output=True, text=True, timeout=180)
    require(call.returncode == 0, call.stdout[-400:] + call.stderr[-400:])
    report = json.loads(call.stdout)
    require(report["ok"] and report["instances"] == params["lanes"] * len(ORDER), report)
    times = [tuple(map(int, line.split(","))) for line in csv.read_text().splitlines()]
    rate, block = params["rate"], params["block"]
    require(len(times) * block == params["frames"] == report["frames"], "Incomplete timing record")
    skip = math.ceil(rate / (4 * block))
    return report, [(wall, cpu, (i + 1) * block % 512)
                    for i, (wall, cpu) in enumerate(times) if i >= skip]


def statistics(rows, budget):
    def stats(i):
        durations = sorted(row[i] for row in rows)
        def us(ns):
            return round(ns / 1000, 4)
        return dict(mean=us(sum(durations) / len(rows)),
                    p99=us(durations[math.ceil(len(rows) * .99) - 1]),
                    p999=us(durations[math.ceil(len(rows) * .999) - 1]),
                    maximum=us(durations[-1]), over=sum(x > budget for x in durations))
    phases = sorted({t[2] for t in rows})
    histogram = []
    for phase in phases:
        values = [t[1] for t in rows if t[2] == phase]
        histogram.append(round(sum(values) / len(values) / 1000, 3))
    return dict(calls=len(rows), wall_us=stats(0), cpu_us=stats(1),
                cpu_mean_by_block_end_modulo_512_us=histogram,
                wall_over_at_phase_zero=sum(a > budget and phase == 0 for a, _, phase in rows),
                over_both=sum(a > budget and b > budget for a, b, _ in rows),
                cpu_at_max_wall_us=max(rows)[1] / 1000)


def main(args):
    digest, stages = setup(args)
    seconds, repetitions = (2, 1) if args.smoke else (10, 3)
    settings = {48000: (64, 128), 96000: (64,), 192000: (32,)}
    if args.smoke:
        settings = {48000: (128,)}
    counts = (1, 4, 8) if not args.smoke else (4,)
    if not args.skip_build:
        host.build()
    results = []
    for rate, blocks in settings.items():
        with tempfile.TemporaryDirectory(prefix="chain ", dir=host.CACHE) as temp:
            directory = Path(temp).resolve()
            render(args, directory, rate, max(counts), seconds)
            cases = [(block, count, kind) for block in blocks for count in counts for kind in stages]
            data, checks = defaultdict(list), defaultdict(list)
            for index in range(repetitions):
                for case in cases if index % 2 == 0 else cases[::-1]:
                    block, count, kind = case
                    chain = at_rate(stages[kind], rate)
                    latency = sum(stage["latency"] for stage in chain)
                    params = dict(rate=rate, frames=seconds * rate, block=block, lanes=count,
                                  expected_latency=latency, chain=chain, bpm=TEMPO)
                    report, rows = time_graph(directory, params)
                    data[case].extend(rows)
                    checks[case].append(report)
                    print(rate, block, count, kind, index + 1, report["max_abs"],
                          statistics(rows, 1e9 * block / rate)["wall_us"], file=sys.stderr, flush=True)
            for case in cases:
                block, count, kind = case
                budget = 1e9 * block / rate
                samples = sum(r["samples"] for r in checks[case])
                require(samples == count * seconds * rate * repetitions * 2, "Incomplete audio")
                results.append(dict(rate=rate, block=block, tracks=count, latency_samples=latency, format=kind, samples=samples,
                                    max_abs=max(r["max_abs"] for r in checks[case]),
                                    deadline_us=round(budget / 1000, 4), **statistics(data[case], budget)))
    cpu = subprocess.check_output(["sysctl", "-n", "machdep.cpu.brand_string"], text=True).strip()
    return dict(ok=True, mud_sha256=digest, cpu=cpu, macos=platform.mac_ver()[0], effects=ORDER,
                bpm=TEMPO, seconds=seconds, passes=repetitions,
                skip_ms=250, timed_graphs=sum(r["calls"] for r in results),
                plugin_calls=sum(r["calls"] * r["tracks"] * len(ORDER) for r in results),
                samples=sum(r["samples"] for r in results), max_abs=max(r["max_abs"] for r in results),
                results=results)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--mud", type=Path, default=host.ROOT / "target/release/mud")
    parser.add_argument("--dist", type=Path, default=host.ROOT / "dist")
    parser.add_argument("--smoke", action="store_true")
    parser.add_argument("--skip-build", action="store_true")
    opts = parser.parse_args()
    opts.mud, opts.dist = opts.mud.resolve(), opts.dist.resolve()
    print(json.dumps(main(opts), allow_nan=False, indent=2))
