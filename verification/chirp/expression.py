"""Regression checks for held notes, vibrato and fast legato changes."""

from tempfile import TemporaryDirectory

import numpy as np
from check import render
from scipy.signal import hilbert, savgol_filter


def stereo(x):
    return np.column_stack((x, x)).astype("float32")


def centred(folder, rate):
    # Amplitude changes alone must not wind up a phase error on a tuned vowel.
    t = np.arange(rate * 2) / rate
    amplitude = 0.2 * (0.62 + 0.25 * np.sin(2 * np.pi * t * 6) + 0.1 * np.cos(2 * np.pi * t * 13))
    errors = []
    for hz in (110, 220, 440):
        phase = 2 * np.pi * hz * t
        voice = (
            np.sin(phase)
            + 0.6 * np.sin(2 * phase)
            + 0.5 * np.cos(3 * phase)
            + 0.3 * np.cos(5 * phase)
            + 0.25 * np.sin(9 * phase)
        )
        x = stereo(amplitude * voice)
        y = render(folder, rate, x)
        errors.append(20 * np.log10(max(1e-12, np.linalg.norm(y - x) / np.linalg.norm(x))))
    print(f"{rate} Hz, worst centred residual {max(errors):.2f} dB")
    assert max(errors) < -85, errors


def vibrato(folder, rate):
    # Hold one key even if a modulation repeatedly crosses a semitone boundary.
    t = np.arange(rate * 2) / rate
    cases = [
        (0.12, 0.45),
        (0.35, 0.26),
        (0.45, 0.30),
        (-0.42, 0.45),
        (0.28, 0.68),
        (0.65, 0.28),
        (0.57, 0.55),
        (-0.39, 0.49),
        (0.04, 0.82),
    ]
    signals = []
    for centre, depth in cases:
        f = 220 * 2 ** ((centre + depth * np.sin(2 * np.pi * t * 5.5 + 0.5)) / 12)
        signals.append(0.35 * np.sin(np.cumsum(f) * 2 * np.pi / rate))
    x = stereo(np.concatenate(signals))
    keys = render(folder, rate, x, "--tap", "selected")[:, 0]
    y = render(folder, rate, x)[:, 0]
    errors, depths = [], []
    for i, (centre, depth) in enumerate(cases):
        begin = 2 * rate * i
        span = slice(begin + rate, begin + int(1.85 * rate))
        target = round(57 + centre)
        assert np.all(keys[span] == target), (centre, depth, np.unique(keys[span]))
        # Measure audible modulation in the render independently of the tap.
        phase = np.unwrap(np.angle(hilbert(y[begin : begin + 2 * rate].astype(float))))
        instant = savgol_filter(np.diff(phase), 2 * (rate // 240) + 1, 2) * rate / (2 * np.pi)
        freq = instant[rate : int(rate * 1.85)]
        notes = 57 + 12 * np.log2(freq / 220)
        errors.append(abs(np.mean(notes) - target) * 100)
        depths.append(np.std(notes) * np.sqrt(2) / depth)
    print(
        f"{rate} Hz, {len(cases)} vibratos, no key flips, worst centre error "
        f"{max(errors):.2f} cents, depth {min(depths):.2f}–{max(depths):.2f} of input"
    )
    assert max(errors) < 6 and min(depths) > 0.75 and max(depths) < 1.18


def scoop(folder, rate):
    # Slide across the G/A boundary, then hold 32 cents sharp of A.
    # Measure the render itself so simply disabling tuning cannot pass.
    t = np.arange(rate) / rate
    f = 220 * 2 ** ((.32 - 1.85 * np.clip(1 - t / .130, 0, 1) ** 1.35) / 12)
    voice = .3 * np.sin(np.cumsum(f) * 2 * np.pi / rate)
    wet = render(folder, rate, stereo(voice), "--set", "glide=20", "--set", "scale=Major")[:, 0]
    phase = np.unwrap(np.angle(hilbert(wet.astype(float))))
    hz = savgol_filter(np.diff(phase), 2 * int(.007 * rate) + 1, 2) * rate / (2 * np.pi)
    slide = slice(int(.04 * rate), int(.11 * rate))
    hold = slice(int(.28 * rate), int(.8 * rate))
    assert np.all(hz[slide] > 0) and np.all(hz[hold] > 0)
    change = np.percentile(abs(1200 * np.log2(hz[slide] / f[1:][slide])), 95)
    error = np.median(abs(1200 * np.log2(hz[hold] / 220)))
    print(f"{rate} Hz, scoop change p95 {change:.2f} cents, held error median {error:.2f} cents")
    assert change < 10 and error < 1


def trills(folder, rate):
    # Identical repetition rate to vibrato, but with deliberate plateaus.
    t = np.arange(2 * rate) / rate
    ticks = np.arange(len(t)) % (rate // 10)
    late = (t > 0.2) & (ticks >= 0.06 * rate)
    tests = []
    for distance in (1, 2, 3, 4, 7):
        intended = 57 + distance * (np.arange(len(t)) // (rate // 10) % 2)
        for glide in (0, 0.02, 0.04):
            previous = np.roll(intended, rate // 10)
            alpha = np.minimum(1, ticks / max(1, rate * glide)) if glide else np.ones_like(t)
            note = np.where(t < 0.1, 57, previous + (intended - previous) * alpha)
            f = 220 * 2 ** ((note - 57) / 12)
            x = 0.35 * np.sin(np.cumsum(f) * 2 * np.pi / rate)
            tests.append((x, intended))
    x = stereo(np.concatenate([signal for signal, _ in tests]))
    keys = render(folder, rate, x, "--tap", "selected")[:, 0].reshape(len(tests), -1)
    scores = [np.mean(actual[late] == expected[late]) for actual, (_, expected) in zip(keys, tests)]
    print(f"{rate} Hz, {len(tests)} trills, worst settled accuracy {min(scores):.2%}")
    assert min(scores) > 0.995, scores


if __name__ == "__main__":
    with TemporaryDirectory() as directory:
        for sample_rate in (44100, 48000, 96000):
            centred(directory, sample_rate)
            vibrato(directory, sample_rate)
            scoop(directory, sample_rate)
            trills(directory, sample_rate)
