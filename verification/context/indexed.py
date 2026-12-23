#!/usr/bin/env python3
"""Compare process-level costs of bounded spectrogram reads on one fixed WAV."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import statistics
import subprocess
import tempfile
import time


CASES = {
    "text_matrix": "--fields dbfs",
    "json_matrix": "--json --fields dbfs",
    "indexed": "--json --fields dbfs.171.10,dbfs.1.30,dbfs.22.60,hop",
    "selected": "--json --at 20.01,2.3,8.15 --hz 133,3590,11700 --fields points.0.dbfs,points.7.dbfs,hop",
    "summary": "--json --fields summary.loudest",
}


def run(exe, args, cwd):
    with tempfile.TemporaryFile() as output:
        t = time.perf_counter_ns()
        with subprocess.Popen([exe, "analyze", "spectrogram", "clip.wav", *args.split()], cwd=cwd, stdout=output) as proc:
            _, status, usage = os.wait4(proc.pid, 0)
            proc.returncode = os.waitstatus_to_exitcode(status)
            elapsed = time.perf_counter_ns() - t
            assert proc.returncode == 0, args
        output.seek(0)
        body = output.read()
    assert 0 < len(body) <= 1024
    scale = 1024 if platform.system() == "Linux" else 1
    return body, dict(rss=scale * usage.ru_maxrss, wall=elapsed / 1e6,
                      cpu=(usage.ru_utime + usage.ru_stime) * 1000)


def compare(before, after, repeats):
    assert repeats >= 3
    report = dict(
        schema="mud.indexed.v1", repeats=repeats, platform=platform.system(),
        arch=platform.machine(), keys=list(CASES), frames=24 * 48000,
        sha256={key: hashlib.sha256(exe.read_bytes()).hexdigest()
                for key, exe in [("before", before), ("after", after)]},
        method="Alternating order after one warmup. Independent CLI processes. Median wall and CPU ms. Median peak RSS in bytes.",
        cases={})
    with tempfile.TemporaryDirectory() as root:
        subprocess.run([after, "-q", "render", "generate", "demo", "--rate", "48000", "--seconds", "24",
                        "--out", "clip.wav"], cwd=root, check=True)
        for key, args in CASES.items():
            expected = run(before, args, root)[0]
            assert expected == run(after, args, root)[0], key
            samples = {"before": [], "after": []}
            for i in range(repeats):
                order = [("before", before), ("after", after)]
                for label, exe in order if i % 2 == 0 else reversed(order):
                    actual, cost = run(exe, args, root)
                    assert actual == expected, key
                    samples[label].append(cost)
            row = dict(args=args, stdout_bytes=len(expected), equal=True)
            for label, costs in samples.items():
                row[label] = {metric: round(statistics.median(p[metric] for p in costs), 4)
                              for metric in costs[0]}
            report["cases"][key] = row
    return report


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("before", type=Path, help="Release build at 7a39bcc")
    p.add_argument("after", type=Path, help="Release build at 60948de, before the automatic grid changed")
    p.add_argument("--repeat", type=int, default=9)
    args = p.parse_args()
    os.environ.pop("MUD_ROOT", None)
    print(json.dumps(compare(args.before.resolve(), args.after.resolve(), args.repeat), indent=2))
