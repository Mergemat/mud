"""Verify window and rate probes against independently fitted float WAVs."""

import argparse
from array import array
import json
from math import atan2, cos, degrees, fsum, hypot, log10, sin, tau
import os
from pathlib import Path
import shutil
from statistics import median
import struct
import subprocess
import sys
import tempfile
import time


ROOT = Path(__file__).resolve().parents[2]
RATES = (44100, 48000, 96000, 192000)
WINDOWS = ("0.003..0.015", "0.5..0.58")
TONES = (440, 1000, 3200, 5100, 7600, 11000, 13000, 16000)


def fit(samples, rate, hz, start, end):
    # Solve for in-phase and quadrature coefficients after removing the
    # mean of each column. No FFT bins or assumption of an integral cycle.
    def center(values):
        mean = fsum(values) / len(values)
        return [v - mean for v in values]

    def dot(x, y):
        return fsum(a*b for a, b in zip(x, y))

    u = center([sin(tau*hz*n/rate) for n in range(start, end)])
    v = center([cos(tau*hz*n/rate) for n in range(start, end)])
    x = center(samples[start:end])
    uu, uv, vv = dot(u, u), dot(u, v), dot(v, v)
    xu, xv = dot(x, u), dot(x, v)
    det = uu*vv - uv*uv
    a, b = (xu*vv - xv*uv) / det, (xv*uu - xu*uv) / det
    return hypot(a, b), degrees(atan2(b, a))


def stereo(path):
    with path.open("rb") as f:
        assert f.read(4) == b"RIFF"
        f.seek(8)
        assert f.read(4) == b"WAVE"
        while True:
            key, size = struct.unpack("<4sI", f.read(8))
            if key == b"fmt ":
                assert struct.unpack("<HH", f.read(4)) == (3, 2)
                size -= 4
            if key == b"data":
                data = array("f")
                data.fromfile(f, size//4)
                if sys.byteorder != "little":
                    data.byteswap()
                return data[::2], data[1::2]
            f.seek(size + size % 2, 1)


def check(binary, plugin, args, cwd):
    def run(*command):
        data = subprocess.check_output([binary, *map(str, command), "--full", "--json"], cwd=cwd)
        result = json.loads(data)
        assert result["ok"] and not result.get("faults")
        return result

    def probe(rates, windows):
        return run("analyze", "probe", plugin, "--hz", args.hz, "--db", args.db,
                   "--rate", ",".join(map(str, rates)), "--window", ",".join(windows))

    result = probe(RATES, WINDOWS)
    assert (result["runs"], result["count"]) == (len(RATES), len(RATES)*len(WINDOWS))
    measurements = []
    gain_error, phase_error = 0., 0.
    for i, rate in enumerate(RATES):
        # Continue past the last window by more than the declared latency.
        latency = result["latency_by_rate"][i]
        seconds = .6 + latency / rate
        run("render", "generate", "sine", "--freq", args.hz, "--amp", 10**(args.db/20),
            "--seconds", seconds, "--rate", rate, "--out", "dry.wav")
        render = run("render", plugin, "--align", "--input", "dry.wav", "--out", "wet.wav", "--block", 73)
        assert render["latency_samples"] == latency
        dry, wet = stereo(cwd / "dry.wav"), stereo(cwd / "wet.wav")
        values = []
        for j, interval in enumerate(WINDOWS):
            row = result["rows"][i*len(WINDOWS)+j]
            single = probe([rate], [interval])["rows"][0]
            for field in ("left", "right", "rate", "start_frame", "end_frame", "peak", "thd_db", "thdn_db"):
                assert single.get(field) == row.get(field), (rate, interval, field)
            start, end = [int(float(x)*rate+.5) for x in interval.split("..")]
            assert (row["start_frame"], row["end_frame"]) == (start, end)
            for ch, name in enumerate(("left", "right")):
                a, p = fit(dry[ch], rate, args.hz, start, end)
                b, q = fit(wet[ch], rate, args.hz, start, end)
                gain_error = max(gain_error, abs(20*log10(b/a) - row[name]["gain_db"]))
                phase_error = max(phase_error, abs((q-p-row[name]["phase_deg"] + 180) % 360 - 180))
            values.append(row["left"]["gain_db"])
        measurements.append(dict(rate=rate, latency_samples=latency, onset_db=values[0], held_db=values[1]))
    assert gain_error < .0002 and phase_error < .002, (gain_error, phase_error)

    # A separate exercise mirrors the eight simultaneous tones in the trial.
    chord = ("analyze", "probe", plugin, "--together", "--hz", ",".join(map(str, TONES)), "--db", "-26", "--rate")
    grid = run(*chord, ",".join(map(str, RATES)))
    for i, rate in enumerate(RATES):
        ref = run(*chord, rate)
        for j, each in enumerate(ref["rows"]):
            target = grid["rows"][i*len(TONES)+j]
            assert all(target[k] == each[k] for k in ("hz", "left", "right", "peak", "rate"))

    def separate():
        for sr in RATES:
            for interval in WINDOWS:
                probe([sr], [interval])

    samples = dict(separate=[], combined=[])
    for i in range(args.rounds):
        for label in (["separate", "combined"] if i % 2 == 0 else ["combined", "separate"]):
            t = time.perf_counter()
            if label == "combined":
                probe(RATES, WINDOWS)
            else:
                separate()
            samples[label].append(1000*(time.perf_counter()-t))
    timings = {name: round(median(rows), 3) for name, rows in samples.items()}
    return dict(name=result["name"], hz=args.hz, dbfs=args.db, latency=result["latency_samples"],
                rows=measurements, max_gain_error_db=gain_error, max_phase_error_deg=phase_error,
                separate_match=True, chord_rows=grid["count"], rounds=args.rounds, median_ms=timings)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--mud", required=True)
    parser.add_argument("--plugin", type=Path, default=ROOT / "tests/plugins/BandCut.mud")
    parser.add_argument("--hz", type=float, default=5100.)
    parser.add_argument("--db", type=float, default=-1.12)
    parser.add_argument("--rounds", type=int, default=5)
    args = parser.parse_args()
    path = shutil.which(args.mud)
    if not path or Path(path).resolve() == ROOT / "mud" or args.rounds < 1:
        parser.error("Use a native MUD binary and a positive round count")
    scratch = ROOT / ".tools/batchperf"
    scratch.mkdir(exist_ok=True, parents=True)
    os.environ["MUD_CACHE"] = str(scratch / "cache")
    with tempfile.TemporaryDirectory(dir=scratch, prefix="probe-") as tmp:
        os.environ["TMPDIR"] = tmp
        report = check(Path(path).resolve(), args.plugin.resolve(), args, Path(tmp))
    print(json.dumps(report, indent=2))


if __name__ == "__main__":
    main()
