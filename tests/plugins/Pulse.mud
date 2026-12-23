// Tempo-synced echo. ctx.beat is in milliseconds.
// Ratio 0.75 is a dotted eighth. 0.5 is straight and 1/3 is a triplet.
plugin Pulse { code: "Wpls", tail: 60s }

params {
    ratio    = 0.75  in 0.125..2    { smooth: 0ms }
    manual   = 375ms in 10ms..2000ms { smooth: 25ms }
    feedback = 0.36  in 0..0.72     { smooth: 15ms }
    mix      = 0.35  in 0..1        { smooth: 12ms }
}

state line = delay(2s)

fn process(x, ctx) {
    let tap_time = if ctx.has_tempo { min(2s, ctx.beat * ratio) } else { manual }
    let echo = tap("delayed", line.at(tap_time))
    line.push(x + echo * feedback)
    lerp(x, echo, mix)
}
