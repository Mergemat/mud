enable f16;

struct Material {
    tint: vec4h,
    opacity: f16,
}
@group(0) @binding(0) var<storage,read> materials: array<Material>;

struct Targets {
    @location(0) base: vec4f,
    @location(1) mask: vec4f,
    @builtin(frag_depth) depth: f32,
    @builtin(sample_mask) coverage: u32,
}

@fragment fn paint(@builtin(sample_index) i: u32, @builtin(sample_mask) coverage: u32) -> Targets {
    let v = materials[i];
    return Targets(vec4f(v.tint), vec4f(f32(v.opacity)), 0.5, coverage & 3u);
}

@fragment fn depthOnly() -> @builtin(frag_depth) f32 {
    return 0.5;
}

@fragment fn secondary() -> @location(1) vec4f {
    return vec4f(1.);
}
