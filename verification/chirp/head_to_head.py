"""Local, optional comparison with a user-installed AutoTune Advanced VST3.

Run each product at matched displayed retune settings. Pedalboard may compensate
plugin latency, so these rendered waveforms do not establish host latency.
"""

import argparse
from pathlib import Path

import numpy as np
from pedalboard import load_plugin
from scipy.io.wavfile import read, write
from vocals import RATE, compare_colour, dataset, envelope, estimate_note


def perform(path, x, ms, antares):
    plugin = load_plugin(str(path.resolve()))
    if antares:
        plugin.latency_mode = "Live"
        plugin.algorithm = "Modern"
        plugin.vocal_range = "Alto/Tenor"
        plugin.scale = "Chromatic"
        plugin.retune_speed_ms = ms
        assert plugin.latency_mode == "Live" and plugin.retune_speed_ms == ms
    else:
        plugin.parameters["glide_ms"].raw_value = ms / 180
        assert abs(plugin.glide_ms - ms) < 0.001
    print(plugin.name, ms, "ms", flush=True)
    # Put the impulse and test tone inside the same render as the vocals.
    # This catches silence, a dry pass-through and uncompensated timing errors.
    pre = np.zeros(2 * RATE, dtype="float32")
    pre[4096] = 0.4
    pre[RATE // 2 : 3 * RATE // 2] = 0.23 * np.sin(2 * np.pi * 432 * np.arange(RATE) / RATE)
    data = np.stack([np.concatenate([pre, x])] * 2)
    out = plugin(data, RATE, buffer_size=64)
    assert out.shape == data.shape and np.isfinite(out).all()
    peak = np.argmax(np.abs(out[0, : RATE // 4])) - 4096
    hz = np.argmax(abs(np.fft.rfft(out[0, RATE : 3 * RATE // 2], RATE)))
    print(f"  Returned impulse offset {peak} samples, 432 Hz -> {hz} Hz")
    assert abs(peak) <= 1 and abs(hz - 440) <= 1
    return out[0, len(pre) :].copy()


def compare(args):
    x, frames, labels = dataset(args.mir1k, held_out=True)
    sung = labels > 0
    # Keep user-supplied listening material separate from the scored frames.
    if args.listen:
        rate, sample = read(args.listen)
        assert rate == RATE and sample.ndim == 1 and sample.dtype == np.float32
        args.out.mkdir(exist_ok=True, parents=True)
        x = np.concatenate([x, np.zeros(RATE, "float32"), sample])
    source = envelope(x, frames)
    dry = estimate_note(x, frames)
    valid = sung & np.isfinite(dry)
    shared = valid.copy()
    results = {}
    for ms in (20, 0):
        for name, path in [("PitchPlease", args.chirp), ("Antares", args.antares)]:
            y = perform(path, x, ms, name == "Antares")
            if args.listen:
                write(args.out / f"{name}-{ms}.wav", RATE, y[-len(sample) :])
            notes = estimate_note(y, frames)
            shared &= np.isfinite(notes)
            results[name, ms] = (notes, compare_colour(source, envelope(y, frames), sung))
    print(f"{shared.sum()} shared voiced frames, {valid.sum()} in dry recording")
    for (name, ms), (notes, colour) in results.items():
        delta = (notes[shared] - dry[shared]) * 100
        error = abs(notes[shared] - np.round(notes[shared])) * 100
        print(
            f"{name} {ms} ms, semitone distance median {np.median(error):.2f} cents, "
            f"p90 {np.percentile(error, 90):.2f}, moves >100 cents {sum(abs(delta) > 100)}, "
            f"lost {sum(valid & ~np.isfinite(notes))}"
        )
        print(" ", colour)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("mir1k", type=Path)
    parser.add_argument("chirp", type=Path)
    parser.add_argument(
        "--antares", type=Path, default=Path("/Library/Audio/Plug-Ins/VST3/AutoTune Advanced.vst3")
    )
    parser.add_argument("--listen", type=Path, help="Additional mono 48 kHz float32 WAV")
    parser.add_argument("--out", type=Path)
    args = parser.parse_args()
    if bool(args.listen) != bool(args.out):
        parser.error("Supply --listen and --out together")
    compare(args)
