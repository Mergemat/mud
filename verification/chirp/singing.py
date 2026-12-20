"""Measure target chatter and rendered pitch motion on VocalSet's repeated opening note."""

import argparse
import os
from pathlib import Path
from subprocess import run
from tempfile import TemporaryDirectory

import numpy as np
import parselmouth
from scipy.io.wavfile import read, write

ENTRY = Path(__file__).resolve().parents[2] / "plugins/PitchPlease/Sound.mud"
RATE = 44100


def pitch(x):
    track = parselmouth.Sound(x, RATE).to_pitch(time_step=0.01, pitch_floor=65, pitch_ceiling=950)
    f = track.selected_array["frequency"]
    return track.xs(), np.where(f > 0, 69 + 12 * np.log2(np.maximum(1, f) / 440), np.nan)


def measure(folder, source, entry):
    paths = sorted(p for p in source.rglob("*_row_vibrato.wav") if not p.name.startswith("."))
    assert paths, "Point at VocalSet FULL or the extracted row vibrato files"
    clips = []
    for path in paths:
        sound = parselmouth.Sound(str(path))
        assert sound.sampling_frequency == RATE and sound.n_channels == 1
        clips.append(np.pad(sound.values[0, : 2 * RATE], (0, RATE // 4)))
    inputs = np.stack(clips)
    write(folder / "dry.wav", RATE, inputs.flatten().astype("float32"))

    def render(name, *options):
        dest = folder / (name + ".wav")
        run(
            [
                os.environ.get("MUD_CLI", "./mud"),
                "render",
                entry,
                "--input",
                folder / "dry.wav",
                "--out",
                dest,
                "--block",
                "64",
                "--quiet",
                *options,
            ],
            check=True,
        )
        sr, data = read(dest)
        assert sr == RATE and np.isfinite(data).all()
        return data[:, 0].reshape(inputs.shape)

    targets = render("keys", "--tap", "selected")
    wet = render("wet")
    changes, residuals, depths = [], [], []
    lost, total = 0, 0
    for x, keys, y in zip(inputs, targets, wet):
        t, dry_note = pitch(x)
        _, wet_note = pitch(y)
        # "Row, row" repeats the tonic. Use a fixed slice after first phonation,
        # and count transitions between adjacent active keys, excluding gaps.
        onset = t[np.flatnonzero(np.isfinite(dry_note))[0]]
        sample = np.rint(RATE * (onset + np.arange(0.24, 1.36, 0.01))).astype(int)
        selected = keys[sample]
        active = (selected[1:] > 0) & (selected[:-1] > 0)
        changes.append(np.sum((np.diff(selected) != 0) & active))
        voiced = (t >= onset + 0.24) & (t < onset + 1.36) & np.isfinite(dry_note)
        valid = voiced & np.isfinite(wet_note)
        total += voiced.sum()
        lost += voiced.sum() - valid.sum()
        assert valid.sum() > 20
        # Subtract a constant tuning offset. Any remaining change to the
        # contour could be either desirable correction or loss of expression.
        delta = wet_note[valid] - dry_note[valid]
        residuals.append(100 * np.median(abs(delta - np.median(delta))))

        def span(notes):
            return np.diff(np.percentile(notes, [10, 90]))[0]

        depths.append(span(wet_note[valid]) / max(0.01, span(dry_note[valid])))
    print(
        f"{len(paths)} singers, {sum(changes)} key transitions, mean {np.mean(changes):.2f} per excerpt"
    )
    print(
        f"Median contour deviation {np.median(residuals):.2f} cents, pitch span ratio "
        f"{np.median(depths):.3f}, voiced frames lost {lost}/{total}"
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("source", type=Path)
    parser.add_argument("--entry", type=Path, default=ENTRY)
    args = parser.parse_args()
    with TemporaryDirectory() as directory:
        measure(Path(directory), args.source, args.entry)
