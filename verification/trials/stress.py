#!/usr/bin/env python3
"""Rebuild all 16 stress inputs via public render and inspect the resulting PCM directly."""
import argparse
import array
import itertools
import json
from pathlib import Path
import statistics
import subprocess
import sys
import tempfile
import time


def run(wave, plugin, directory):
    def call(command, *flags):
        argv = [str(wave), command, str(plugin), *map(str, flags), "--full", "--json"]
        start = time.perf_counter_ns()
        report = json.loads(subprocess.check_output(argv))
        return report, (time.perf_counter_ns() - start) / 1e6

    measured, _ = call("test")
    cases = []
    captured, independent = directory / "case.wav", directory / "manual.wav"
    for rate, block in itertools.product([44100, 48000, 96000, 192000], [31, 64, 257, 1024]):
        key = f"{rate}/{block}"
        trial, _ = call("test", "--replay", key, "--out", captured)
        recipe = trial["stress"]
        assert recipe["rate"] == rate and recipe["block"] == block and recipe["case"] == key
        seconds = (1.0 if block == 31 else .08)
        frame_count = recipe["frames"]
        frames = round(seconds * rate)
        delta = frame_count - frames
        assert delta >= 0
        settings = []
        for name, value in recipe["initial"].items():
            settings.extend(["--set", f"{name}={value}"])
            settings.extend(["--at", f"{(frame_count//3)/rate}:{name}={recipe['target'][name]}"])
        render, _ = call("render", "--rate", rate, "--block", block, "--amp", ".6", "--signal", "noise",
                         "--seed", 29, "--seconds", frame_count / rate, "--out", independent, *settings)
        assert render["latency_samples"] == delta and render["faults"] == trial["faults"] == 0
        raw = captured.read_bytes()
        assert raw == independent.read_bytes()
        assert raw[:4] == b"RIFF" and raw[8:12] == b"WAVE"
        samples = array.array("f", raw[-frame_count*8:])
        if sys.byteorder != "little":
            samples.byteswap()
        pos = max(range(len(samples)), key=lambda i: abs(samples[i]))
        peak = abs(samples[pos])
        assert peak == trial["stress_peak"]
        assert recipe["frame"] == (pos//2 if peak else None)
        assert recipe["channel"] == (("left", "right")[pos%2] if peak else None)
        cases.append(dict(case=key, frames=frame_count, peak=peak, peak_frame=recipe["frame"]))
    high = max(cases, key=lambda c: c["peak"])
    assert high["case"] == measured["stress"]["case"] and high["peak"] == measured["stress_peak"]
    # Interleave warm runs. Each event starts a real CLI process.
    timings = {"grid": [], "replay": []}
    for n in range(7):
        for scenario in (["grid", "replay"] if n%2 == 0 else ["replay", "grid"]):
            flags = ["--replay", high["case"]] if scenario == "replay" else []
            value, ms = call("test", *flags)
            assert value["stress"] == measured["stress"]
            timings[scenario].append(round(ms, 3))
    return dict(plugin=measured["name"], checks=measured["checks"], highest=high, matching_cases=cases,
                matching_stereo_frames=sum(c["frames"] for c in cases),
                comparison="Whole stereo float WAVs byte for byte with independent wave render plus raw peak scans",
                method="Seven warm process pairs in alternating order. Grid includes sibling suite.",
                wall_ms=timings, median_ms={k: statistics.median(v) for k, v in timings.items()})


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("plugin", type=Path)
    parser.add_argument("--wave", type=Path, default=Path("target/release/wave"))
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as temp:
        print(json.dumps(run(args.wave.resolve(), args.plugin, Path(temp)), indent=2))
