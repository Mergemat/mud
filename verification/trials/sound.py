#!/usr/bin/env python3
"""Measure the last three author submissions from their rendered WAVs, independently of Wave's meters."""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import tempfile

import numpy as np
from scipy.io import wavfile
from scipy.signal import welch


def require(ok, message):
    if not ok:
        raise ValueError(message)


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def samples(path):
    rate, raw = wavfile.read(path)
    audio = raw.astype("float64")
    if raw.dtype.kind == "i":
        audio /= 2. ** (8 * raw.dtype.itemsize - 1)
    else:
        require(raw.dtype.kind == "f", "Expected signed PCM or float")
    require(np.isfinite(audio).all(), "Non-finite samples")
    return rate, audio


def render(exe, source, output, *args):
    subprocess.run([exe, "-q", "render", source, *args, "--align", "--out", output],
                   check=True, timeout=90)
    return samples(output)


def gunk(exe, project, temp):
    src = project / "Gunk.wave"
    tone = temp / "tone.wav"
    rate = 48000
    x = np.arange(2 * rate, dtype="float64") / rate
    signal = (10 ** (-12/20) * np.sin(2*np.pi*997*x)).astype("float32")
    wavfile.write(tone, rate, np.column_stack((signal, signal)))
    results = []
    for index, setting in enumerate(("on=0", "circuit=0", "circuit=1", "circuit=2")):
        hz, audio = render(exe, src, temp / f"sat{index}.wav", "--input", tone, "--set", setting)
        require(hz == rate and audio.shape == (rate*2, 2), "Gunk duration")
        # Drop 750 ms of start-up history. A second contains exactly 997 cycles.
        y = audio[36000:84000, 0]
        amplitudes = np.abs(np.fft.rfft(y)) * (2/rate)
        harmonics = amplitudes[997::997][:20]
        thd = float(np.linalg.norm(harmonics[1:]) / harmonics[0])
        results.append(dict(set=setting, fundamental_dbfs=float(20*np.log10(harmonics[0])),
                            peak=float(abs(audio).max()), thd_percent=100*thd,
                            largest_partial=int(np.argmax(harmonics[1:]) + 2)))
    require(results[0]["thd_percent"] < 0.01 < min(r["thd_percent"] for r in results[1:]), "Saturator contrast")
    return dict(source=digest(src), rate=rate, sine_hz=997, peak_dbfs=-12, orders=[2,20], rows=results)


def wisp(exe, project, temp):
    src = project / "Wisp.wave"
    x = np.zeros((48000 * 16, 2), dtype="float32")
    x[0, :] = 0.5
    wavfile.write(temp/"hit.wav", 48000, x)
    hz, wet = render(exe, src, temp/"tail.wav", "--input", temp/"hit.wav", "--set", "mix=100")
    require(hz == 48000 and wet.shape == x.shape, "Delay length")
    env = np.max(np.abs(wet), axis=1)
    active = np.flatnonzero(env >= 10 ** (-90/20))
    peak_times = np.argmax(np.abs(wet), axis=0) / hz
    tail = wet[hz:hz*6]
    stereo = float(np.linalg.norm(tail[:, 0] - tail[:, 1]) / np.linalg.norm(tail[:, 0] + tail[:, 1]))
    require(active.size and active[-1] > hz and active[-1] < 15*hz and stereo > 0.01, "Stereo delay tail")
    return dict(source=digest(src), rate=hz, impulse_peak=0.5, mix=100, peak_s=peak_times.tolist(),
                peak=float(env.max()), threshold_dbfs=-90, first_s=float(active[0]/hz), last_s=float(active[-1]/hz),
                side_to_mid_db_1_to_6_s=float(20*np.log10(stereo)))


def softwing(exe, project, temp):
    src = project / "Softwing.wave"
    rows = []
    for i, clip in enumerate(("Glass keys.wav", "Bright drums.wav")):
        path = project / "audio" / clip
        rate, dry = samples(path)
        hz, wet = render(exe, src, temp/f"smooth{i}.wav", "--input", path)
        require(hz == rate and wet.shape == dry.shape, "Smoother alignment")
        f, power = welch(np.stack((dry,wet)), fs=rate, axis=1, nperseg=8192, noverlap=4096,
                         window="hann", detrend=False)
        bands = []
        for low, high in ((30,1500), (3000,8000), (10500,19000)):
            energy = power[:, (low <= f) & (f < high), :].sum(axis=(1,2))
            bands.append(dict(low=low, high=high, gain_db=float(10*np.log10(energy[1]/energy[0]))))
        require(bands[1]["gain_db"] < -1 and max(abs(bands[j]["gain_db"]) for j in (0,2)) < 0.05,
                "Smoother must preserve lows and air")
        rows.append(dict(clip=clip, audio_sha256=digest(path), rate=rate, bands=bands))
    return dict(source=digest(src), fft=8192, hop=4096, rows=rows)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path, help="Private rebuild directory containing 7, 8 and 9")
    parser.add_argument("--wave", type=Path, default=Path("target/release/wave"))
    opts = parser.parse_args()
    exe = opts.wave.resolve(strict=True)
    report = dict(ok=True, wave_sha256=digest(exe))
    with tempfile.TemporaryDirectory(prefix="wave-sound-") as work:
        for index, case in enumerate((gunk, wisp, softwing), start=7):
            report[case.__name__] = case(exe, opts.directory / str(index), Path(work))
    print(json.dumps(report, indent=2, allow_nan=False))
