// Minimal smooth dB trim effect.
// Test: mud check gain.mud && mud test gain.mud && mud bench gain.mud --rate 48000 --block 64
plugin Gain { code: "Mgai" }

param trim = 0dB in -48dB..12dB

fn process(x) {
    x * gain(trim)
}
