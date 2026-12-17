# Native editor analysis

A native scene can request a waveform, spectrum, scrolling spectrogram or
numeric readings. All plots in one scene share a single
[analysis worker](../host/NativeAnalysis.hpp). It runs at low priority and
publishes a complete frame for the editor to draw. For measurements over
an entire render use the [offline lab](ANALYSIS.md).

## Reading the display

- Waveforms show the latest 4,096 aligned samples per channel at the host
  rate. Time runs from left to right. During startup, zeros fill the left
  edge until the first complete window arrives.
- A spectrum spans 2,049 bins from DC through Nyquist, spaced by the host
  sample rate divided by 4,096. A unit-amplitude sine centered on an
  interior bin in both channels reads 0 dBFS. The same signal in one
  channel reads −3.0103 dBFS. Reversing one channel's polarity preserves
  the spectrum. The floor is −144 dBFS.
- `delta` subtracts the input level from the output level at each bin,
  after applying the display floor. It measures observed change, which
  can include harmonics, echoes or other new energy.
- The spectrogram shows six seconds of output, newest at the right.
  The worker captures 30 columns per second of aligned audio. Each
  column has 256 logarithmic rows from the first positive bin to
  Nyquist. Wide rows retain the strongest bin. Narrow rows use the
  nearest bin. Frequencies above Nyquist are blank.
- `peakHz` reports the center frequency of the strongest calibrated bin.
  A Nyquist tone can tie the adjacent Hann lobe, in which case the
  endpoint wins. A silent spectrum yields zero.
- `peak` reports sample peak in dBFS. `rms` reports the square root of
  mean power in dBFS. The combined peak uses the louder channel and
  combined RMS averages channel powers. Only valid samples count.
- `correlation` is the Pearson correlation of left and right after
  subtracting each channel's mean. A constant channel leaves it undefined.
- `monoLoss` measures the drop in dB when folding to `(L + R) / 2`,
  relative to stereo RMS. Identical channels give zero, one silent
  channel gives 3.0103 dB and complete cancellation gives infinity.
  A silent pair reports zero loss.

The transform applies a Hann window sampled at half-sample offsets.
Accelerate computes a complex double-precision FFT with left as the real
part and right as the imaginary part. Adding the powers at a bin and its
mirror cancels the cross term. Divide that sum by 2,048² for interior bins
or 4,096² at DC and Nyquist, then convert power to dB. This matches the
[HTML bridge](../ui/bridge.js) calibration. Waveforms and time-domain
readings alone require no FFT.

## Timing and ownership

The audio callback uses the existing [single-producer queue](../host/Scope.hpp).
Only a visible scene requesting analysis enables capture. The callback
copies paired dry and processed channels around one ordinary render call.
It publishes complete 256-frame packets. Queue capacity is 32,768 frames.
All delay compensation runs on the consumer using the
[same alignment ring](../host/AnalysisHistory.hpp) as the HTML editor.
The ring omits unpaired wet samples until the processor's declared latency
has elapsed. It replaces nonfinite display samples with zero.

The worker wakes approximately every 15 ms. The editor can skip snapshots.
An atomic exchange gives the editor one stable frame while the worker
can replace an unread frame in the other slot. No editor callback reads
audio-thread memory. The sample counter controls spectrogram advancement,
so repaint delays alone cannot stretch the time axis. As a work bound,
host rates below 7,680 Hz have at most one new column per packet.

A reset, queue overrun or sample-rate change starts a fresh segment.
The worker clears the frame once when packets stop, after a hold of at
least 120 ms adjusted for large render blocks. Hiding the view stops
capture and joins the worker. The internal pause operation keeps the
last displayed frame and starts a fresh segment on resume.

## Reproduce the checks

After JUCE setup on macOS, run this from the checkout. The script also
accepts a JUCE checkout path as its first argument.

```sh
verification/analysis/check.sh
```

The [test](../verification/analysis/check.cpp) compares selected bins with
a direct DFT of each real channel. It also checks DC, Nyquist, anti-phase
audio, silence, nonfinite input, mono duplication, 72- and 8,448-sample
latency, queue overflow, reset, a rate change, pause, worker restart and
six-second history wrap under irregular delivery.

One run on an Apple M5 Pro, macOS 27.2.1, Apple Clang 21.0.0 at `-O3`
gave the following wall times in microseconds at 48 kHz.

| Frames per callback | Work | Calls | Mean | p99 | Max | Misses |
| ---: | --- | ---: | ---: | ---: | ---: | ---: |
| 32 | Capture off | 48,000 | 0.015 | 0.042 | 6.709 | 0 |
| 32 | Capture on | 48,000 | 0.022 | 0.042 | 1.916 | 0 |
| 32 | Worker and frame copy | 2,000 | 58.106 | 75.542 | 92.500 | 0 |
| 128 | Capture off | 12,000 | 0.017 | 0.042 | 0.125 | 0 |
| 128 | Capture on | 12,000 | 0.049 | 0.084 | 0.500 | 0 |
| 128 | Worker and frame copy | 2,000 | 58.145 | 75.625 | 88.625 | 0 |

Each callback inverted both channels and ran with or without queue
capture. The test detected zero C++ allocations inside these callbacks.
It timed the worker separately on the same thread, draining 768 frames
at a time, measuring both spectra and levels, advancing the spectrogram
and copying the complete display frame. The first 50 batches warmed
the code. Callback deadlines were 667 and 2,667 µs respectively. The
worker comparison used a 16,000 µs batch interval. Clock resolution
was about 0.042 µs, so single short calls can measure zero.

These figures isolate queue and analysis work. They exclude rendering
an actual effect, scheduling contention between worker and callback,
drawing, and DAW overhead. Rerun on the target machine and check the
finished bundle before drawing conclusions about deadline safety.
