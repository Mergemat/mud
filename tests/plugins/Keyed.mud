plugin Keyed { code: "Wkey" }

param depth = 0.8 in 0..1 { smooth: 5ms }

use "workshop/Tools.mud"

fn process(x, side_l, side_r, midi, ctx) {
    let external = max(abs(side_l), abs(side_r))
    let trigger = max(external, max(midi.note(60), midi.cc(1)))
    let ctrl = tap("control", follow(trigger, exp(-1 / (ctx.rate * 3ms)), exp(-1 / (ctx.rate * 85ms))))
    x * (1 - depth * min(1, ctrl))
}
