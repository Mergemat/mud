// Stereo-linked feed-forward compressor with explicit stereo I/O.
// Runs ONE stereo pass per frame (detector runs once for both channels).
plugin Compressor { code: "Mcmp" }

params {
    threshold = -18dB in -48dB..0dB
    ratio     = 4     in 1..20
    attack    = 5ms   in 0.5ms..100ms { smooth: 0ms }
    release   = 80ms  in 10ms..500ms  { smooth: 0ms }
    mix       = 1     in 0..1         { smooth: 15ms }
}

fn follow(x, att, rel) {
    state env = 0
    let pole = if x > env { att } else { rel }
    env = x + pole * (env - x)
    env
}

fn process(l, r, ctx) {
    let att = exp(-1 / (ctx.rate * attack))
    let rel = exp(-1 / (ctx.rate * release))
    let slope = 1 - 1 / ratio

    let env = max(abs(l), abs(r)) |> follow(att, rel)
    let over_db = max(0dB, db(max(env, 1e-6)) - threshold)
    let gr = tap("reduction", gain(-over_db * slope))
    (lerp(l, l * gr, mix), lerp(r, r * gr, mix))
}
