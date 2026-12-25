fn mud(uv: vec2f) -> vec4f {
    let scale = mat2x2f(vec2f(u.params[0], 0.), vec2f(0., 1.));
    return vec4f(scale * uv, 0., 1.);
}
