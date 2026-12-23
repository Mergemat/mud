#!/usr/bin/env python3
"""Compare the three-tone probe, rendered WAVs and numerical WebKit readouts."""
import argparse
import json
from pathlib import Path
import shutil
import subprocess

import numpy as np
from scipy.io import wavfile

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
RATES = (44100, 48000, 96000, 192000)
TONES = (600, 3200, 16000)
N = 4096


def bin_levels(frames):
    # The documented half-sample Hann. Compute the two channels separately.
    window = np.sin(np.pi * (np.arange(N) + 0.5) / N) ** 2
    spectrum = np.fft.rfft(frames[-N:] * window[:, None], axis=0)
    amplitudes = np.abs(spectrum) * (4 / N)
    amplitudes[[0, -1]] *= 0.5
    return 10 * np.log10(np.maximum(10 ** -14.4, np.mean(amplitudes**2, axis=1)))


def gains(rate, dry, wet):
    # Exactly 100 ms with integer cycles for all three frequencies.
    t = np.arange(rate // 10) / rate
    fit = np.exp(-2j * np.pi * np.outer(TONES, t))
    return 20 * np.log10(np.abs((fit @ wet[-t.size:]) / (fit @ dry[-t.size:])))


def check(mud, out):
    def call(*args):
        result = subprocess.run([mud, "--json", "--full", *map(str, args)], cwd=out, text=True,
                                capture_output=True, timeout=60)
        if result.returncode:
            raise RuntimeError((result.stdout + result.stderr)[-1000:])
        obj = json.loads(result.stdout)
        assert obj["ok"]
        return obj

    plugin = ROOT / "tests/plugins/BandCut.mud"
    probe = call("analyze", "probe", plugin, "--rate", ",".join(map(str, RATES)), "--db", "-24",
                 "--hz", ",".join(map(str, TONES)), "--together", "--window", "0.006..0.02,0.40..0.50")
    assert len(probe["rows"]) == len(RATES) * len(TONES) * 2
    findings = []
    for rate in RATES:
        case = [p for p in probe["rows"] if p["rate"] == rate]
        assert not any(p["faults"] for p in case)
        steady = [p for p in case if p["start_s"] == 0.4]
        assert [p["hz"] for p in steady] == list(TONES)
        measured = np.array([[p[c]["gain_db"] for c in ["left", "right"]] for p in steady])
        assert np.max(np.abs(measured[[0, 2]])) < 0.00001
        assert np.max(np.abs(measured[1] + 9)) < 0.1

        frames = rate // 2
        t = np.arange(rate, dtype=np.float64) / rate
        phases = 2 * np.pi * np.outer(t, TONES)
        # Vary stereo phase so a mid-only analyzer could not pass this test.
        dry = (np.column_stack([np.sin(phases).sum(1),
                                np.sin(phases + [np.pi, 0.41, np.pi]).sum(1)])
               * 10 ** (-24 / 20)).astype("f4")
        source, processed = f"dry-{rate}.wav", f"wet-{rate}.wav"
        wavfile.write(out / source, rate, dry)
        render = call("render", plugin, "--input", source, "--align", "--out", processed)
        assert (render["faults"], render["frames"]) == (0, rate)
        sr, wet = wavfile.read(out / processed)
        assert sr == rate and wet.shape == dry.shape and np.isfinite(wet).all()
        dry, wet = dry[:frames], wet[:frames]
        actual = gains(rate, dry, wet)
        assert np.max(np.abs(measured - actual)) < 0.1, (rate, measured, actual)
        pre, post = bin_levels(dry), bin_levels(wet)
        hz = np.arange(len(pre)) * rate / N
        audible = (hz >= 20) & (hz <= 20000)
        consider = audible & (pre >= max(-84, pre[audible].max() - 42))
        peak = max(0, (pre - post)[consider].max())
        snap = call("snapshot", plugin, "--input", source, "--time", "0.5",
                    "--script", HERE / "read_bandcut.js", "--out", f"bandcut-{rate}.png")
        assert snap["audio_time_s"] == 0.5 and not snap["errors"]
        displayed = snap["script"]
        errors = [abs(peak - displayed["peak"])]
        for (read, before, after, change), target in zip(displayed["readouts"], [600, 16000, 3200]):
            i = round(read * N / rate)
            assert i == round(target * N / rate) and abs(hz[i] - read) <= 0.051, (rate, read, target)
            errors += [abs(before - pre[i]), abs(after - post[i]), abs(change - (post[i] - pre[i]))]
        assert len(errors) == 10 and max(errors) <= 0.051, (rate, errors)
        findings.append({"rate": rate, "probe_gain_db": measured[:, 0].tolist(),
                         "wav_gain_db": actual.tolist(), "observed_reduction_db": float(peak),
                         "ui": displayed, "max_display_error_db": float(max(errors))})
    return {"ok": True, "tones_hz": TONES, "level_dbfs_per_tone": -24, "window_s": [0.4, 0.5],
            "ui_columns": ["bin_hz", "input_dbfs", "output_dbfs", "delta_db"],
            "ui_tone_order_hz": [600, 16000, 3200], "rates": findings}


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("--mud", default="mud")
    cli.add_argument("--out", type=Path, default=ROOT / "out/validation/display")
    options = cli.parse_args()
    options.out.mkdir(parents=True, exist_ok=True)
    print(json.dumps(check(Path(shutil.which(options.mud)).resolve(), options.out.resolve()), indent=2))
