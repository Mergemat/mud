plugin Prism { code: "Ywlt", tail: 36s, view: "prism/View.mudx" }

params {
    time     = 360ms in 80ms..800ms { smooth: 45ms }
    feedback = 0.4   in 0..0.78     { smooth: 24ms }
    mix      = 0.38  in 0..1        { smooth: 15ms }
}

state {
    trail    = delay(800ms)
    softened = 0
}

// Two early reflections exchange positions across the stereo field.
// Each trip around the full delay softens the top end a little more.
fn process(x, ctx) {
    let near = trail.at(time * (0.5 + 0.25 * ctx.channel))
    let far = trail.at(time * (0.75 - 0.25 * ctx.channel))
    let last = trail.at(time)
    let pole = exp(-tau * (5200Hz / ctx.rate))
    softened += (1 - pole) * (last - softened)
    trail.push(x + tanh(feedback * softened))
    let wet = 0.5 * near + 0.2 * far + 0.3 * last
    lerp(x, wet, mix)
}
