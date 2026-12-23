// Exercise libm and the full buffer budget.
plugin MathProbe { code: "Wmaa" }

param tone = 300Hz in 25Hz..20000Hz { smooth: 21ms }

state {
    history  = delay(60s)
    history2 = delay(60s)
    osc      = phasor()
}

fn process(x, ctx) {
    let z = clamp(x * 0.25, -0.45, 0.45)
    let w = z + 1
    let a = sin(z) + cos(z) + tan(z) + atan(z)
    let b = exp(z) + pow(2, z) + sqrt(w) + tanh(z)
    let c = log(w) + log10(w) + log2(w) + pow(w, z)
    let d = floor(w) + ceil(w) + round(z) + fract(w)
    let e = gain(-6dB) + abs(z) + osc.step(tone)
    let memory = history.at(0.03ms)
    history.push(z)
    let memory2 = history2.at(20ms)
    history2.push(ctx.other)
    lerp(memory + memory2, (a + b + c + d + e) * 0.01, 0.5)
}
