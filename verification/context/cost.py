#!/usr/bin/env python3
"""Measure time, peak resident memory and returned data with separate Wave processes."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import shutil
import shlex
import statistics
import subprocess
import tempfile
import time


ROOT = Path(__file__).resolve().parents[2]
LEVELS = {
    "whole": "analyze clip.wav --json --full",
    "brief": "analyze clip.wav",
    "sample": "analyze clip.wav --json --fields peak_dbfs,rms_dbfs,correlation",
    "loudness": "analyze clip.wav --json --fields lufs,lra_lu,short_term_lufs",
    "inter_sample": "analyze clip.wav --json --fields true_peak_channels",
    "spectrum": "analyze clip.wav --json --fields centroid_hz,rolloff_95_hz,flatness",
    "points": "analyze clip.wav --json --at 0.128,5.217,19.321 --fields points.peak_dbfs,points.momentary_lufs",
    "render": "render Trim.wave --input clip.wav --out result.wav --json --fields faults,frames,aligned",
    "render_levels": "render Trim.wave --input clip.wav --out result.wav --json --fields faults,metrics.lufs,metrics.peak_dbfs",
}
SPECTROGRAM = {
    "matrix": "spectrogram clip.wav --json --full --fields dbfs",
    "page": "spectrogram clip.wav --json --page 80,10,3,8 --fields dbfs,selection",
    "cells": "spectrogram clip.wav --json --fields dbfs.80.10,dbfs.82.17",
    "at": "spectrogram clip.wav --json --at 0.5,2.2 --hz 1000,3200 --fields points",
    "summary": "spectrogram clip.wav --json --fields frames,bins,summary.loudest",
    "page_default": "spectrogram clip.wav --json --page 80,10,3,8",
    "point_default": "spectrogram clip.wav --json --at 0.5 --hz 1500",
}


def digest(file):
    return hashlib.sha256(file.read_bytes()).hexdigest()


def run(exe, cmd, root):
    render = root / "result.wav"
    if render.exists():
        render.unlink()
    with tempfile.TemporaryFile() as out:
        start = time.perf_counter_ns()
        with subprocess.Popen([exe, *shlex.split(cmd)], cwd=root, stdout=out) as proc:
            _, status, usage = os.wait4(proc.pid, 0)
            elapsed = time.perf_counter_ns()-start
            proc.returncode = os.waitstatus_to_exitcode(status)
            assert proc.returncode == 0, cmd
        out.seek(0)
        body = out.read()
    scale = 1 if platform.system() == "Darwin" else 1024
    return body, digest(render) if render.is_file() else None, dict(
        wall_ms=elapsed/1e6, cpu_ms=1000*(usage.ru_utime + usage.ru_stime), max_rss_bytes=usage.ru_maxrss*scale)


def median(rows):
    return {key: round(statistics.median(row[key] for row in rows), 4) for key in rows[0]}


def compare_levels(expected, output):
    # The reference uses a 400 ms ring for history. A shared meter can
    # wrap on 3 s boundaries, reordering additions in a 400 ms energy sum.
    if output == expected:
        return 0.
    a, b = json.loads(expected), json.loads(output)
    differences = []
    for obj in (a, b):
        if "history" in obj:
            values = [row.pop("momentary_lufs") for row in obj["history"]["rows"]]
        else:
            values = obj.pop("points.momentary_lufs")
        differences.append(values)
    assert a == b and len(differences[0]) == len(differences[1])
    max_error = 0.
    for x, y in zip(*differences):
        if x != y:
            assert isinstance(x,float) and isinstance(y,float)
            max_error = max(max_error,abs(x-y))
    assert max_error < 1e-10, max_error
    return max_error


def benchmark(after, before, repeats):
    assert repeats >= 3
    cases = LEVELS if before else SPECTROGRAM
    executables = {"before": before, "after": after} if before else {"wave": after}
    report = dict(schema="wave.query-cost.v1", repeats=repeats, platform=platform.system(),
                  arch=platform.machine(), stimulus="24 s stereo demo at 48 kHz",
                  cli_sha256={k:digest(v) for k,v in executables.items()},
                  method="One warmup per case and binary, fresh subprocesses in alternating order. "
                         "Median wall and CPU milliseconds and median process peak RSS. Includes startup and file I/O. "
                         "Each binary must repeat stdout and render bytes exactly. Between binaries, identical "
                         "render bytes and field values except 400 ms history readings with tolerance 1e-10 LU.",
                  cases={})
    with tempfile.TemporaryDirectory() as temp:
        root = Path(temp)
        shutil.copy(ROOT / "examples/Trim.wave",root)
        subprocess.run([after, "-q", "generate", "demo", "--rate", "48000", "--seconds", "24",
                        "--out", "clip.wav"], cwd=root, check=True)
        report["input_sha256"] = digest(root / "clip.wav")
        for key, cmd in cases.items():
            expected, audio, _ = run(after,cmd,root)
            if before:
                control, other, _ = run(before,cmd,root)
                error = compare_levels(expected,control)
                assert audio == other, key
            else:
                data = json.loads(expected)
                if key == "matrix":
                    matrix = data["dbfs"]
                    report["grid"] = [len(matrix), len(matrix[0])]
                elif key in ("page","page_default"):
                    assert data["dbfs"] == [row[10:18] for row in matrix[80:83]]
                    assert data["selection"]["windows"]["next"] == 83
                    assert data["selection"]["bins"]["next"] == 18
                elif key == "cells":
                    for i,j in [(80,10), (82,17)]:
                        assert data[f"dbfs.{i}.{j}"] == matrix[i][j]
                elif key in ("at","point_default"):
                    for point in data["points"]:
                        value = matrix[point["frame"]][point["bin"]]
                        if key == "point_default":
                            # Compact JSON rounds to six significant digits.
                            assert abs(point["dbfs"] - value) < .001
                        else:
                            assert point["dbfs"] == value
                elif key == "summary":
                    assert report["grid"] == [data["frames"],data["bins"]]
                if key != "matrix":
                    assert len(expected)<=1024 and not data.get("truncated")
            samples = {label:[] for label in executables}
            for n in range(repeats):
                order = list(executables.items())
                for label, exe in (order if n%2==0 else reversed(order)):
                    output, other, cost = run(exe,cmd,root)
                    assert output == (control if label=="before" else expected) and audio == other,key
                    samples[label].append(cost)
            row = dict(command=cmd, bytes=len(expected), verified=True)
            if before:
                row.update(stdout_exact=(control==expected), max_history_error_lu=error)
            if audio:
                row["render_sha256"] = audio
            for label, costs in samples.items():
                row[label] = median(costs)
            report["cases"][key] = row
    return report


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--wave",type=Path,default=ROOT / "target/release/wave")
    p.add_argument("--levels-against",type=Path,help="Pass a release build of a955115 for levels. Omit for spectrogram queries.")
    p.add_argument("--repeat", type=int, default=9)
    args = p.parse_args()
    os.environ.pop("WAVE_ROOT",None)
    before = args.levels_against.resolve(strict=True) if args.levels_against else None
    print(json.dumps(benchmark(args.wave.resolve(strict=True),before,args.repeat),indent=2))
