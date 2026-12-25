struct Out {
    @builtin(position) position: vec4f,
    @location(0) uv: vec2f,
}

@vertex fn vs(@builtin(vertex_index) index: u32) -> Out {
    let p = vec2f(f32((index << 1u) & 2u), f32(index & 2u));
    return Out(vec4f(p * 2. - 1., 0., 1.), p);
}

@group(0) @binding(0) var photo: texture_2d<f32>;
@group(0) @binding(1) var filtering: sampler;

@fragment fn fs(input: Out) -> @location(0) vec4f {
    let p = input.uv;
    let color = textureSampleGrad(photo, filtering, p, dpdx(p), dpdy(p));
    let bits = bitcast<u32>(color.r);
    switch bits & 3u {
        case 0u, 1u: { return color; }
        default: { return vec4f(color.bgr, 1.); }
    }
}
