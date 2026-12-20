"""Offline evaluation, with user-supplied MIR-1K Wavfile and PitchLabel directories.
Usage: python vocals.py /path/to/MIR-1K [--held-out]. Needs numpy, scipy, praat-parselmouth.
Use MUD_CLI for an uninstalled binary. Only numerical summaries leave the temp folder.
"""

import argparse
import os
from pathlib import Path
from subprocess import run
from tempfile import TemporaryDirectory

import numpy as np
import parselmouth
from scipy.io.wavfile import read, write
from scipy.signal import resample_poly

HERE = Path(__file__).resolve().parent
ENTRY = HERE.parents[1] / "plugins/PitchPlease/Sound.mud"
RATE = 48000


def envelope(signal, frames):
    # Compare short-time level, broad colour and high-frequency loss.
    # Frame centres are fixed to the dataset. No wet-dependent silence gate.
    size = 1920
    window = np.hanning(size)
    bins = np.fft.rfftfreq(size, 1 / RATE)
    edges = np.array([0, 500, 1000, 1500, 2000, 3000, 4000, 5200, 7000])
    bands = np.searchsorted(bins, edges)
    power = []
    offset = np.arange(size) - size // 2
    for batch in np.array_split(frames, 1 + len(frames) // 256):
        samples = signal[batch[:, None] + offset]
        spectrum = np.abs(np.fft.rfft(samples * window, axis=1)) ** 2
        power.append(np.add.reduceat(spectrum, bands, axis=1)[:, :-1])
    return np.sqrt(np.vstack(power))


def compare_colour(source, output, sung):
    # Relative spectral distance (normalised L2) leaves overall gain out.
    source_level = np.linalg.norm(source, axis=1)
    output_level = np.linalg.norm(output, axis=1)
    active = sung & (source_level > source_level.max() * 0.01)
    air = np.linalg.norm(source[:, -2:], axis=1)
    bright = (air > source_level * 0.3) & (source_level > source_level.max() * 0.01)
    db = 20 * np.log10((output_level + 1e-12) / (source_level + 1e-12))
    colour = np.linalg.norm(
        source / (source_level[:, None] + 1e-12) - output / (output_level[:, None] + 1e-12), axis=1
    )
    air_delta = 20 * np.log10((np.linalg.norm(output[:, -2:], axis=1) + 1e-12) / (air + 1e-12))
    return (
        f"colour p50/p95 {np.median(colour[active]):.4f}/{np.percentile(colour[active], 95):.4f}, "
        f"level |dB| p95 {np.percentile(abs(db[active]), 95):.2f}, "
        f"dips >3dB {sum(db[active] < -3)}/{sum(active)}, "
        f"bright |dB| p95 {np.percentile(abs(air_delta[bright]), 95):.2f} ({sum(bright)} frames)"
    )


def dataset(root, held_out):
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
    return dry, frames, labels


def estimate_note(signal, frames):
    pitch = parselmouth.Sound(signal, RATE).to_pitch(
        time_step=0.01, pitch_floor=65, pitch_ceiling=900
    )
    at = np.rint((frames / RATE - pitch.x1) / pitch.dx).astype(int)
    f = pitch.selected_array["frequency"][at.clip(0, pitch.n_frames - 1)]
    return np.where(f > 0, 69 + 12 * np.log2(np.maximum(1, f) / 440), np.nan)


def evaluate(root, folder, held_out, reference=None):
    dry, frames, labels = dataset(root, held_out)
    write(folder / "dry.wav", RATE, dry)

    def render(name, *args):
        dest = folder / (name + ".wav")
        run(
            [
                os.environ.get("MUD_CLI", "./mud"),
                "render",
                ENTRY,
                "--input",
                folder / "dry.wav",
                "--out",
                dest,
                "--block",
                "64",
                "--quiet",
                *args,
            ],
            check=True,
        )
        sr, data = read(dest)
        assert sr == RATE and len(data) == len(dry) and np.isfinite(data).all()
        return data[:, 0] if data.ndim == 2 else data

    estimate = render("pitch", "--tap", "current")[frames]
    sung, detected = labels > 0, estimate > 0
    error = np.abs(labels - estimate)
    print(f"19 clips, {sung.sum()} sung, {(~sung).sum()} unvoiced frames, no timing offset")
    print(f"Within 50 cents (voiced labels) {100 * np.mean(error[sung] < 0.5):.2f}%")
    print(
        f"False alarm {100 * detected[~sung].mean():.2f}%, median detected error {100 * np.median(error[sung & detected]):.2f} cents"
    )

    # Separate instrument: Praat estimates actual waveform periodicity.
    # Keep originally sung frames with a valid estimate in both renders.
    original = estimate_note(dry, frames)
    renders = {}
    for mode, ms in [("default", 32), ("hard", 0)]:
        wet = render(mode, "--set", f"glide={ms}")
        renders["chirp-" + mode] = wet
    if reference:
        for mode in ("default", "fast"):

            def ref(x, mode=mode):
                result = run(
                    [reference, mode],
                    input=x.astype("float32").tobytes(),
                    capture_output=True,
                    check=True,
                )
                y = np.frombuffer(result.stdout, dtype="float32")
                assert len(y) == len(x) and np.isfinite(y).all()
                return y

            impulse = np.zeros(RATE // 2, "float32")
            impulse[4096] = 0.5
            offset = int(np.argmax(abs(ref(impulse)))) - 4096
            assert 0 <= offset < 4096
            print(f"x42 {mode} impulse peak +{offset} samples, aligned before scoring")
            renders["x42-" + mode] = ref(np.pad(dry, (0, offset)))[offset:]
    pitches = {name: estimate_note(x, frames) for name, x in renders.items()}
    # Restrict pitch comparisons to the same frames across every engine.
    # Separately count any voiced frames lost by individual engines.
    valid = sung & np.isfinite(original)
    shared = valid.copy()
    for notes in pitches.values():
        shared &= np.isfinite(notes)

    def distance(notes):
        return np.abs(notes[shared] - np.round(notes[shared])) * 100

    print(
        f"Praat {shared.sum()} shared voiced frames, dry median {np.median(distance(original)):.2f} cents"
    )
    source = envelope(dry, frames)
    for name, notes in pitches.items():
        moves = np.abs(notes[shared] - original[shared])
        lost = np.sum(valid & ~np.isfinite(notes))
        p50, p90 = np.percentile(distance(notes), [50, 90])
        print(
            f"{name} cents median {p50:.2f}, p90 {p90:.2f}, "
            f">100 cent moves {100 * np.mean(moves > 1):.2f}%, lost {lost}/{valid.sum()}"
        )
        print(" ", compare_colour(source, envelope(renders[name], frames), sung))
    assert np.mean(error[sung] < 0.5) > 0.8 and detected[~sung].mean() < 0.12


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("root", type=Path)
    parser.add_argument("--held-out", action="store_true")
    parser.add_argument("--reference", type=Path, help="Optional x42 reference executable")
    args = parser.parse_args()
    with TemporaryDirectory() as folder:
        evaluate(args.root, Path(folder), args.held_out, args.reference)
