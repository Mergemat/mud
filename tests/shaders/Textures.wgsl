@group(0) @binding(0) var atlas: texture_2d_array<f32>;
@group(0) @binding(1) var depth: texture_depth_2d_array;
@group(0) @binding(2) var filtering: sampler;
@group(0) @binding(3) var comparison: sampler_comparison;

@fragment fn shade(@location(0) uv: vec2f) -> @location(0) vec4f {
    let pixel = vec2i(uv * vec2f(textureDimensions(atlas)));
    let base = textureLoad(atlas, pixel, 1, 0);
    let z = textureLoad(depth, pixel, 1, 0);
    let lit = textureSampleCompareLevel(depth, comparison, uv, 1, z, vec2i(1, -1));
    let d = textureSampleLevel(atlas, filtering, uv, 1, 0., vec2i(-1, 1));
    let v = textureGather(1, atlas, filtering, uv, 1);
    return (base + d + v) * lit;
}
