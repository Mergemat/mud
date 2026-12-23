// Tempo-synced stereo echo with feedback low-pass damping and soft saturation.
plugin Delay { code: "Mdly", tail: 8s }

params {
    time     = 250ms in 20ms..1000ms   { smooth: 30ms }
    sync     = Off { Off: 0, Eighth: 0.5, DottedEighth: 0.75, Quarter: 1 } { label: "Tempo Sync" }
    feedback = 0.45  in 0..0.85        { smooth: 15ms }
    tone     = 4800Hz in 600Hz..18000Hz { smooth: 20ms, label: "Damping" }
    mix      = 0.35  in 0..1           { smooth: 12ms }
}

state {
    line = delay(2s)
    lp   = 0
}

fn process(x, ctx) {
    let base_ms = if ctx.has_tempo && sync > 0 { min(1950ms, ctx.beat * sync) } else { time }
    let tap_ms = clamp(base_ms * (1 + 0.03 * ctx.channel), 1ms, 1990ms)
    let alpha = 1 - exp(-tau * (min(tone, ctx.rate * 0.45) / ctx.rate))

    let echo = line.at(tap_ms)
    lp += alpha * (echo - lp)
    line.push(x + tanh(lp * feedback))
    let wet = tap("wet", lp)
    lerp(x, wet, mix)
}
