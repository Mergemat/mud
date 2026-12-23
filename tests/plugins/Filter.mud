plugin Filter { code: "Wflt" }

param cutoff = 1000Hz in 20Hz..20000Hz

state y = 0

fn process(x, ctx) {
    let pole = exp(-tau * (cutoff / ctx.rate))
    y += (1 - pole) * (x - y)
    let _ = tap("residual", x - y)
    y
}
