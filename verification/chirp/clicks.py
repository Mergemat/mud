"""Flag isolated edges added by a packaged VST3 during sung vibrato."""

import argparse
from pathlib import Path

import numpy as np
from pedalboard import load_plugin
from scipy.io.wavfile import read
from scipy.ndimage import maximum_filter1d, uniform_filter1d
from scipy.signal import find_peaks, resample_poly


def scan(source, plugin):
    clips = []
    for path in sorted(source.rglob("*_row_vibrato.wav")):
        if path.name.startswith("."):
            continue
        rate, samples = read(path)
        assert rate == 44100 and samples.dtype == np.int16 and samples.ndim == 1
        dry = resample_poly(samples.astype("float32") / 32768, 160, 147)
        clips.append(np.pad(dry, (0, 12000)))
    assert clips
    x = np.concatenate(clips)
    effect = load_plugin(str(plugin.resolve()))
    effect.root = "C"
    effect.scale = "Major"
    effect.parameters["glide_ms"].raw_value = 20 / 180
    y = effect(np.stack([x, x]), 48000, buffer_size=64)[0]
    assert np.isfinite(y).all() and np.std(y - x) > 0.001

    def edges(audio):
        return abs(np.diff(audio.astype(float), n=3, prepend=[0, 0, 0]))

    # Allow a full low-voice period of movement. Discount energy that was
    # already in the source or is sustained across the surrounding 6 ms.
    neighbourhood = maximum_filter1d(edges(x), 1441)
    wet = edges(y)
    prominence = wet / (0.00025 + neighbourhood + 6 * uniform_filter1d(wet, 301))
    spikes, _ = find_peaks(prominence, distance=1000, height=1.2)
    print(f"{len(clips)} files, {len(spikes)} candidate clicks")
    assert not len(spikes), np.round(spikes[:10] / 48000, 6)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("source", type=Path)
    parser.add_argument("plugin", type=Path)
    args = parser.parse_args()
    scan(args.source, args.plugin)
