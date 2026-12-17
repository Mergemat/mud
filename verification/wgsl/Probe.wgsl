fn mud(uv: vec2f) -> vec4f {
    if (u.live == 0u) { return vec4f(0., 0., 0., 1.); }
    if (uv.x < 0.25) {
        return vec4f(u.params[0], u.params[1], f32(u.paramCount) / 2., 1.);
    }
    if (uv.x < 0.5) {
        return vec4f(u.input[256], u.output[256], u.delta[256], -20.) / -20.;
    }
    if (uv.x < 0.75) {
        return vec4f(u.rms / -20., u.peak / -20., u.peakHz / 6000., 1.);
    }
    if (uv.y < 0.5) {
        return vec4f(u.rate / 48000., u.correlation, u.monoLoss, 1.);
    }
    return vec4f(u.resolution / vec2f(256., 128.), u.time, 0.5);
}
