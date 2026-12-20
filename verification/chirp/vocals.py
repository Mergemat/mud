"""Offline evaluation, with user-supplied MIR-1K Wavfile and PitchLabel directories.
Usage: python vocals.py /path/to/MIR-1K [--held-out]. Needs numpy, scipy, praat-parselmouth.
Use MUD_CLI for an uninstalled binary. Only numerical summaries leave the temp folder.
"""
import argparse
from pathlib import Path
import os
from subprocess import run
from tempfile import TemporaryDirectory

import numpy as np
import parselmouth
from scipy.io.wavfile import read, write
from scipy.signal import resample_poly

HERE = Path(__file__).resolve().parent
ENTRY = HERE.parents[1] / "plugins/Chirp/Sound.mud"
RATE = 48000

def evaluate(root, folder, held_out):
    names = (HERE / "clips.txt").read_text().splitlines()
    subset = names[19:] if held_out else names[:19]
    signals, frames, labels = [], [], []
    start = 0
    for name in subset:
        wav = root / "Wavfile" / (name + ".wav")
        annotation = root / "PitchLabel" / (name + ".pv")
        rate, stereo = read(wav)
        assert rate == 16000 and stereo.shape[1] == 2
        voice = resample_poly(stereo[:, 1].astype("float32") / 32768, 3, 1)
        notes = np.loadtxt(annotation)
        frames.extend(start + 960 * np.arange(1, len(notes) + 1))
        labels.extend(notes)
        signals.extend([voice, np.zeros(RATE // 4, dtype="float32")])
        start += len(voice) + RATE // 4

    frames, labels = np.asarray(frames), np.asarray(labels)
    dry = np.concatenate(signals)
    write(folder / "dry.wav", RATE, dry)
    def render(name, *args):
        dest = folder / (name + ".wav")
        run([os.environ.get("MUD_CLI", "./mud"), "render", ENTRY, "--input",
             folder / "dry.wav", "--out", dest, "--block", "64", "--quiet", *args], check=True)
        sr, data = read(dest)
        assert sr == RATE and len(data) == len(dry) and np.isfinite(data).all()
        return data[:, 0] if data.ndim == 2 else data

    estimate = render("pitch", "--tap", "current")[frames]
    sung, detected = labels > 0, estimate > 0
    error = np.abs(labels - estimate)
    print(f"{len(subset)} clips, {sung.sum()} sung, {(~sung).sum()} unvoiced frames, no timing offset")
    print(f"Within 50 cents (voiced labels) {100*np.mean(error[sung]<.5):.2f}%")
    print(f"False alarm {100*detected[~sung].mean():.2f}%, median detected error {100*np.median(error[sung & detected]):.2f} cents")

    # Separate instrument: Praat estimates actual waveform periodicity.
    # Keep originally sung frames with a valid estimate in both renders.
    def estimate_note(signal):
        pitch = parselmouth.Sound(signal, RATE).to_pitch(time_step=.01, pitch_floor=65, pitch_ceiling=900)
        at = np.rint((frames / RATE - pitch.x1) / pitch.dx).astype(int)
        f = pitch.selected_array["frequency"][at.clip(0, pitch.n_frames - 1)]
        return np.where(f > 0, 69 + 12 * np.log2(np.maximum(1, f)/440), np.nan)
    original = estimate_note(dry)
    for mode, ms in [("default",32), ("hard",0)]:
        wet = render(mode, "--set", f"glide={ms}")
        tuned = estimate_note(wet)
        valid = sung & np.isfinite(tuned) & np.isfinite(original)
        def deviation(midi):
            return 100*np.median(np.abs(midi[valid] - np.round(midi[valid])))
        print(f"{mode}: Praat {valid.sum()} paired frames, median distance to nearest semitone "
              f"{deviation(original):.2f} -> {deviation(tuned):.2f} cents, "
              f">100 cent moves {100*np.mean(np.abs(original[valid]-tuned[valid])>1):.2f}%")
    assert np.mean(error[sung]<.5) > .8 and detected[~sung].mean() < .12

if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("root",type=Path)
    parser.add_argument("--held-out",action="store_true")
    args = parser.parse_args()
    with TemporaryDirectory() as folder:
        evaluate(args.root,Path(folder),args.held_out)
