# Several tracks on one host thread

The test loads actual VST3 and AUv2 products and schedules several
instances on a single ordinary thread. It deliberately lines up the
spectral transforms. There is no audio device, mixer, disk I/O, GUI,
parallel processing or sleep in the timed interval. This isolates
a demanding part of a session. A DAW can distribute independent tracks
across cores and has other work to do as well.

## Setup

Start with the native SDK, a built CLI matching [the release](../../reports/validation.json)
and the five packaged effects in `dist/`. These tests load the AU factory
inside the test process. They leave registration and plugin folders alone.

```sh
python3 -B verification/host/chain.py --smoke
python3 -B verification/host/chain.py > out/chain.json
python3 -B verification/host/chain_spread.py > out/chain-spread.json
python3 -B verification/host/chain_spread.py --headroom > out/chain-headroom.json
```

The [host](Chain.h) creates fresh copies of BandCut, Ember, Parallax, Pulse
and Trace on each track, in that order. Each graph runs one format.
Tracks play the ten-second performance at 96 BPM with different input
amplitudes, from 0.50 down to 0.22. The host requires 2,120 samples of
reported chain latency. A separate offline render passes the same
recording through five successive CLI invocations at an unrelated
127-frame block size. The host compares every float sample, including
startup. It rejects nonfinite samples and absolute error above 0.00001.

We time one call across **all tracks**. The wall clock surrounds buffer
views and processing. The thread CPU clock also includes both wall-clock
reads. Thread time can help identify sustained CPU pressure. Its
resolution and the nested measurements limit comparisons between short
calls. A wall overrun counts when processing takes longer than one audio
block. Actual device underruns and late starts are outside this test.

Each condition uses three passes, reversing the order every other pass.
Discard the first 250 ms rounded up to a block boundary for timing. Pool
the remaining times and take nearest-rank percentiles. The machine was
an Apple M5 Pro running macOS 27.2.1 under normal system load. Other
work was running. This makes the tail of the distribution particularly
important to repeat.

## Packaged effects

The [matrix](../../reports/chain.json) covers 1, 4 and 8 tracks in
each format, 1,513,674 timed graph calls and 32,796,270 timed plugin
calls. All 599,040,000 compared samples matched exactly. Below are the
eight-track cases, 40 instances per graph.

| Rate · block | Deadline µs | VST3 mean µs | AU mean µs | VST3 p99.9 µs | AU p99.9 µs | VST3 / AU late | Blocks per format |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 48 kHz · 64 | 1,333.33 | 67.38 | 68.88 | 253.71 | 259.50 | 0 / 0 | 21,936 |
| 48 kHz · 128 | 2,666.67 | 129.48 | 131.90 | 401.46 | 317.04 | 0 / 0 | 10,968 |
| 96 kHz · 64 | 666.67 | 67.19 | 68.48 | 252.08 | 259.79 | 0 / 0 | 43,875 |
| 192 kHz · 32 | 166.67 | 36.40 | 37.53 | 231.08 | 234.79 | 10,973 / 10,971 | 175,500 |

At 48 and 96 kHz all 460,674 graph calls across the three track counts
fit the budget. At 192 kHz and 32 frames the five-instance graphs had
zero misses and the 20-instance graphs had one VST3 and two AU misses.
The forty-instance workload consistently exceeded the budget at a
specific point in the spectral cycle.

Lumen uses a 2,048-point FFT and advances by 512 samples. All eight
instances hit that boundary on the same block. At 32 frames per buffer
it happens every 16 calls. For the 40-instance VST3 run, mean CPU time
rose from 25.42 µs in the block just after a boundary to 211.21 µs at
the boundary itself. The measured average cost across all blocks was
only 21.8% of the deadline. All 10,971 measured transform boundaries
exceeded the elapsed budget, plus two blocks elsewhere in the cycle.

## Moving the work

The historical [paired experiment](../../reports/chain-spread.json) changed one DSP
declaration, `spectral 2048 {` to `spectral 2048 spread {`. It also used a
separate bundle identity for the local variant. The schedule used for that run added 64 samples, 0.333 ms at 192 kHz.
[Current scheduling](../../skills/mud/references/spectral.md#callback-timing) spreads a 2048-point stage automatically without extra latency. A byte comparison matched all
15,359,488 overlapping stereo frames from the two Lumen processors
after this shift. Parallax uses a moving delay downstream, so each
complete chain is checked against its own offline reference. Both
passed exactly.

| Format · 32 frames | Mean µs | p99.9 µs | Highest mean CPU by block position, µs | Missed / 175,500 |
| --- | ---: | ---: | ---: | ---: |
| VST3 original | 36.15 | 230.75 | 209.69 | 10,977 |
| VST3 spread | 37.68 | 131.29 | 113.28 | 31 |
| AU original | 38.16 | 252.29 | 216.67 | 10,971 |
| AU spread | 40.24 | 170.96 | 118.78 | 238 |

The timing array `cpu_mean_by_block_end_modulo_512_us` is indexed by
the block's end sample modulo 512, starting at zero, then advancing
by the current block size. In the spread run the busiest position moved
from sample 0 to sample 64. The listening page plots this pair under
**Performance**.

## Buffer size and repeatability

In the [follow-up](../../reports/chain-headroom.json), a repeated 32-frame
spread run had 112 VST3 and 35 AU elapsed misses. At 64 frames, elapsed
misses in the original schedule ranged from 37 to 294 for VST3 and 28 to
150 for AU across the two experiments. The spread run at 64 frames had
52 and 13 respectively. Each 64-frame setting measured 87,750 blocks
per format.

At 128 frames the original 40-instance graph had one elapsed overrun
per format in 43,875 blocks each. Maximum thread CPU times were 649.46
and 640.58 µs respectively, below the 666.67 µs budget. The elapsed
maxima were 1,283.75 and 671.79 µs. These runs support using a larger
buffer for this graph at 192 kHz. For 32-frame monitoring, measure each
target host with the intended number of simultaneous processors and
remeasure at the actual session rate. Large transforms now split work automatically.
