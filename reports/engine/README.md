# Native editor and inference verification

Run from the repository root with a configured `mud`. Measurements were made on
an Apple M5 Pro running macOS 27.2.1. Only the example projects and their local
assets were copied into a new directory for the installed CLI tests. No DAW
session or global plugin installation was involved.

## Motion and shaders

```sh
mud rehearse tests/plugins/Orbit.mud --build --capture dist/a --duration 2 \
    --at 0 --fps 30 --script tests/plugins/orbit/drag.json --movie dist/Orbit.mov
mud rehearse tests/plugins/Orbit.mud --capture dist/b --duration 2 \
    --at 0 --fps 30 --script tests/plugins/orbit/drag.json --baseline dist/a
mud rehearse tests/plugins/Prism.mud --build --capture dist/gpu --duration 2 \
    --at 0 --fps 30 --movie dist/Prism.mov
```

[Orbit](Orbit.json) ran two XY drags with four assertions. The [second take](Orbit-repeat.json)
matched all PNG pixels at zero tolerance. The two stereo WAV files matched
byte for byte. The scripted VST3 test covers Orbit's custom XY pad. The
separate AU and VST3 accessibility test only automates built-in slider
widgets and explicitly skips the pad. The [Prism take](Prism.json)
checks completion of one Metal draw per frame. An older product without
draw accounting was rejected. Elapsed times cover offline processing and
image export and must not be interpreted as live FPS.

The [WGSL checks](../../verification/wgsl/) compare Metal and Vulkan output with
WebGPU. Linux testing used ARM64 with a software Vulkan driver. No Windows
runtime measurement was made.

## Sound and model cost

```sh
for name in Orbit Prism Neural; do
  mud test tests/plugins/$name.mud
  mud build tests/plugins/$name.mud
  mud validate tests/plugins/$name.mud --editor
  mud web tests/plugins/$name.mud --out dist/$name.html
  mud validate tests/plugins/$name.mud --web dist/$name.html --play
done
node verification/scene_web/orbit.cjs dist/Orbit.html
mud bench tests/plugins/Neural.mud --rate 48000 --block 128 --iterations 20000 --automate
```

The three test suites completed 37, 37 and 39 checks respectively. Native AU
and VST3 outputs matched the reference kernel exactly on all three plugins
over 24,000 stereo frames each. Reopen, recall, bypass and web playback passed.
Maximum sample errors from the WebAssembly kernels were 1.192e-7 for Orbit,
2.980e-8 for Prism and 2.086e-7 for Neural. Orbit's web drag and double-click
reset passed on Chromium and WebKit.

[Neural benchmark](Neural-bench.json) measured a mean callback of 32.129 µs
with a 2,666.67 µs deadline. The 99.9th percentile was 73.042 µs. No deadline
misses occurred. This is an in-process stereo kernel measurement with automation,
excluding host and display overhead. The [PyTorch comparison](../../verification/models/)
found maximum absolute errors of 2.98e-7 for Neural and 1.19e-7 for a stacked
conditioned network at blocks of 1, 37 and 512.
