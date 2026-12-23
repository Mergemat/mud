#!/usr/bin/env python3
"""Independent short-tone, cancellation and cross-spectrum references for MUD."""
import argparse
import json
from pathlib import Path
import subprocess
import tempfile

import numpy as np
import soundfile as sf


def measure(mud, path, rate, size, stereo, fields):
    sf.write(path, stereo, rate, subtype="FLOAT")
    return json.loads(subprocess.check_output([
        mud, "analyze", "spectrum", path, "--channel", "stereo", "--fft", str(size),
        "--fields", fields, "--json", "--full",
    ]))


def coherent(x, n):
    # Compute two real FFTs separately. MUD uses a single complex FFT.
    w = np.square(np.sin(np.pi * (np.arange(n) + .5) / n))
    starts = np.unique(np.r_[np.arange(0, len(x) - n, n//2, dtype=int), len(x)-n])
    frames = x[starts[:, None] + np.arange(n), :].astype(float)
    left, right = [np.fft.rfft(frames[:, :, k] * w[None, :]) for k in (0, 1)]
    scale = np.full(n//2+1, 2/w.sum())
    scale[[0, -1]] *= .5
    left, right = left * scale, right * scale
    gate = 10**(-144./20)
    supported = (np.abs(left) >= gate) & (np.abs(right) >= gate)
    # The first and last active starts suffice to test pairwise separation.
    lo = np.where(supported, starts[:, None], np.inf).min(axis=0)
    hi = np.where(supported, starts[:, None], -np.inf).max(axis=0)
    independent = hi - lo >= n
    left_power = np.mean(np.abs(left)**2, axis=0)
    right_power = np.mean(np.abs(right)**2, axis=0)
    valid = independent & (left_power >= gate**2) & (right_power >= gate**2)
    cross = (left.conj()*right).mean(axis=0)
    return valid, np.abs(cross[valid])**2 / (left_power[valid] * right_power[valid])


def check(mud, path):
    rng = np.random.default_rng(45120)
    tone_err, worst = [], None
    for rate in (44100, 48000, 96000, 192000):
        for n in (1024, 4096, 16384):
            for length in (n//4, n//2+3, n-1, n, n+1, 2*n):
                db = rng.uniform(-58, 2)
                hz = rng.uniform(.05, .42) * rate
                phase = rng.uniform(0, 2*np.pi)
                x = 10**(db/20) * np.sin(np.arange(length)*2*np.pi*(hz/rate) + phase)
                data = measure(mud, path, rate, n, np.column_stack([x, -x]).astype("f4"),
                               "peak_hz,peak_dbfs,peak_bin,summary.peaks,stereo.worst_fold")
                peak = data["summary.peaks"][0]
                assert peak["hz"] == data["peak_hz"] and peak["dbfs"] == data["peak_dbfs"]
                fold = data["stereo.worst_fold"]
                assert fold["mono_null"] and fold["bin"] == data["peak_bin"]
                assert abs(fold["hz"] - hz) <= .5002 * rate/n
                err = (abs(hz-peak["hz"]), abs(db-peak["dbfs"]), abs(hz-peak["hz"])*n/rate)
                if not tone_err or err[0] > max(e[0] for e in tone_err):
                    worst = dict(hz=hz, measured=peak["hz"], rate=rate, length=length, fft=n)
                tone_err.append(err)
    hz, db, bins = np.max(tone_err, axis=0)
    assert bins < .0005 and db < .001, (hz, db, bins, worst)
    runs, decisions, estimates, error = 0, 0, 0, 0.
    for n in (1024, 4096, 8192):
        length = 5*n+n//7
        data = rng.standard_normal((length, 2)).astype("f4") * .02
        for mode in ("silence", "one", "straddle", "two", "independent", "filtered", "split", "low", "polarity"):
            x = data.copy()
            if mode == "silence":
                x.fill(0)
            elif mode == "one":
                x[n//6:] = 0
            elif mode == "straddle":
                x[:n//2] = 0
                x[3*n//4:] = 0
            elif mode == "two":
                x[n//8:2*n] = 0
                x[2*n+n//8:] = 0
            elif mode == "filtered":
                x[:, 1] += .7*np.roll(x[:, 0], 3)
            elif mode == "split":
                x[:2*n, 0] = 0
                x[2*n:, 1] = 0
            elif mode == "low":
                x *= .0001
            elif mode == "polarity":
                x[:, 1] = -x[:, 0]
            valid, expected = coherent(x, n)
            observed = measure(mud, path, 48000, n, x, "coherence,stereo.coherence_available,rl_phase_deg")
            vector = np.array(observed["coherence"], dtype=float)
            assert np.array_equal(np.isfinite(vector), valid), (n, mode)
            assert bool(np.any(valid)) == observed["stereo.coherence_available"]
            if mode in ("one", "straddle"):
                assert not np.any(valid)
                assert any(v is not None for v in observed["rl_phase_deg"])
            if np.any(valid):
                error = max(error, np.max(abs(vector[valid]-expected)))
            runs += 1
            decisions += len(valid)
            estimates += len(expected)
    assert error < 1e-10, error
    return dict(seed=45120, tones=len(tone_err), max_hz=float(hz), max_db=float(db),
                max_bins=float(bins), worst_frequency=worst, all_fold_bins_match=True,
                stereo_cases=runs, coherence_cells=decisions, valid_cells=estimates, max_coherence_error=float(error))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--mud", type=Path, default=Path("target/release/mud"))
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as tmp:
        print(json.dumps(check(args.mud.resolve(), Path(tmp)/"signal.wav"), indent=2))
