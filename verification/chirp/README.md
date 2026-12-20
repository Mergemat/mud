# Chirp listening and regression checks

Run from the repo root. The offline checks need Python, NumPy and SciPy.
The singing benchmark also uses praat-parselmouth.

```sh
export MUD_CLI=./mud
./mud test plugins/Chirp/Sound.mud
python3 verification/chirp/check.py
python3 verification/chirp/quality.py
python3 verification/chirp/vocals.py "$MIR1K" --held-out
```

Use the Wavfile and PitchLabel directories of MIR-1K. The two halves of
clips.txt use different recordings by the same 19 singers. Pitch detection
uses annotations at their original timestamps. Praat measures distance to
the closest semitone in rendered audio. It cannot tell which note the
singer intended or how natural a correction sounds.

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
