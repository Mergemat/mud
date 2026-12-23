state {
    line   = delay(1s)
    lfo1   = phasor()
    lfo2   = phasor()
    memory = 0
    dc     = 0
}

// Keep the loop gain bounded as the input colours the line.
fn colour(x, g) {
    tanh(x * g) / sqrt(g)
}

fn process(x, ctx) {
    let orbit = lfo1.step(0.31Hz)
    let wow = sin(tau * (orbit + ctx.channel * 0.27))
    let flutter = sin(tau * lfo2.step(3.71Hz))
    let offset = drift * (wow + 0.08 * flutter + ctx.channel * 0.7)
    let delayed = tap("echo", line.at(time + offset))
    let cutoff = min(tone, ctx.rate * 0.45)
    let pole = exp(-tau * (cutoff / ctx.rate))
    memory += (1 - pole) * (delayed - memory)
    dc += (1 - exp(-tau * (28Hz / ctx.rate))) * (memory - dc)
    let wet = tap("returnPath", memory - dc)
    let feed = colour(x, gain(drive))
    line.push(feed + tanh(feedback * wet))
    lerp(x, wet, mix)
}
