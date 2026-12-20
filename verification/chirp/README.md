# PitchPlease listening and regression checks

Run from the repo root. The offline checks need Python, NumPy and SciPy.
The singing benchmark also uses praat-parselmouth.

```sh
export MUD_CLI=./mud
./mud test plugins/PitchPlease/Sound.mud
python3 verification/chirp/check.py
python3 verification/chirp/quality.py
python3 verification/chirp/expression.py
python3 verification/chirp/vocals.py "$MIR1K" --held-out
```

Use the Wavfile and PitchLabel directories of MIR-1K. The two halves of
clips.txt use different recordings by the same 19 singers. Pitch detection
uses annotations at their original timestamps. Praat measures distance to
the closest semitone in rendered audio. It cannot tell which note the
singer intended or how natural a correction sounds.

The spectral check uses eight bands up to 7 kHz, measured every 20 ms
through a 40 ms Hann window. Colour is the Euclidean distance between
unit-length band magnitude vectors. Level dips are measured against the
input at the same frame. Bright frames have over 9% of energy above 4 kHz.
These measurements can flag changes for listening. They include expected
changes from moving a harmonic between bands.

## Vibrato on recorded singing

Point this check at [VocalSet](https://zenodo.org/records/1193957) by
Wilkins, Seetharaman, Wahl and Pardo, or just its 19 row vibrato WAVs.

```sh
python3 verification/chirp/singing.py "$VOCALSET/FULL"
```

On each opening repeated note, count target changes in the 1.12 seconds
starting 240 ms after first voicing. Praat measures changes in the pitch
contour after removing the median offset and compares the 10th to 90th
percentile span. An untouched recording scores perfectly for preservation.
Pair these results with the correction tests in `check.py` and `expression.py`.

## Optional external reference

Use a separate [x42 checkout](https://github.com/x42/fat1.lv2/tree/96b3da42673b8bb270e49acc6727ee7f9d53a20d)
and FFTW 3 single precision. Set X42 to the checkout root. This adapter
runs the upstream mono retuner at 48 kHz in blocks of 64. It runs the
default settings and a fast configuration with fast mode and 20 ms filter.
The script measures and compensates each reference impulse peak, then
scores every render on a shared set of frames and reports missing frames
separately. The reference is built only for local comparison.

```sh
c++ -O3 -std=c++17 -I"$X42/src" verification/chirp/reference.cpp \
  "$X42/src/retuner.cc" "$X42/src/resampler.cc" "$X42/src/resampler-table.cc" \
  -lfftw3f -lpthread -o /tmp/chirp-reference
python3 verification/chirp/vocals.py "$MIR1K" --held-out --reference /tmp/chirp-reference
```

## Matched commercial reference

With Pedalboard 0.9.26 and a licensed AutoTune Advanced VST3 installed locally, run

```sh
python3 verification/chirp/head_to_head.py "$MIR1K" out/PitchPlease/PitchPlease.vst3
```

Both VST3s get identical dual-mono audio at 48 kHz, 64 frames per block,
chromatic, 20 ms and 0 ms. Antares uses Live, Modern and Alto/Tenor. PitchPlease
uses Auto range. A 432 Hz probe must come back at 440 Hz. The host may
compensate delay. Use `mud validate` to check reported plugin latency.
Results measure distance to the nearest semitone, with separate checks for
large shifts, lost voicing and spectral changes. A semitone can be in tune
and still be the wrong note.

To screen the complete VocalSet row takes for new isolated transients, run
`python3 verification/chirp/clicks.py "$VOCALSET/FULL" out/PitchPlease/PitchPlease.vst3`.
This uses Pedalboard at 48 kHz in C major with 20 ms retune. It compares
sharp edges against nearby dry samples. A clean scan still needs a listen.
