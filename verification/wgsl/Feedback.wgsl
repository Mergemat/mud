// Signed and HDR values ensure intermediate passes don't clamp or premultiply.
fn mud(uv: vec2f) -> vec4f {
    if (passInfo.index == 0u) {
        return vec4f(mudPrevious(uv).r + 0.125, -0.5, 2., passInfo.dt);
    }
    let v = mudSource(uv);
    if (passInfo.index == 1u) { return v + vec4f(0.125, 0., 0., 0.); }
    if (passInfo.index == 2u) { return v * vec4f(1., -1., 0.125, 1.); }
    if (uv.x < 0.25) { return vec4f(v.rgb, 1.); }
    if (uv.x < 0.5) { return vec4f(f32(passInfo.frame) / 8., v.a * 5., u.custom[63], 1.); }
    if (uv.x < 0.75) { return mudImage(vec2f(0.125, uv.y)); }
    // Each pixel has precisely one subpixel sample in this interval.
    let coverage = select(0., 1., fract(uv.x * u.resolution.x) < 0.25);
    return vec4f(coverage, f32(passInfo.count) / 4., u.resolution.y / 128., 1.);
}
