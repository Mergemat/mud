// Deliberately reuse the same binding in two groups, including group 0.
// The two kernels exchange the data through a persistent storage buffer.
override lanes: u32 = 4u;
@group(0) @binding(0) var<uniform> palette: vec4f;
@group(2) @binding(0) var<storage, read_write> bins: array<f32>;
@group(1) @binding(3) var hot: texture_2d<f32>;
@group(3) @binding(3) var cold: texture_2d<f32>;

var<workgroup> tile: array<f32, lanes>;
@compute @workgroup_size(lanes)
fn fill(@builtin(local_invocation_index) i: u32) {
    tile[i] = palette.x;
    workgroupBarrier();
    bins[i] = tile[lanes - 1u - i];
}

@compute @workgroup_size(lanes)
fn scaleBins(@builtin(local_invocation_index) i: u32) {
    bins[i] *= palette.z;
}

fn mud(uv: vec2f) -> vec4f {
    if passInfo.index == 0u {
        let a = textureSampleLevel(hot, mudSampler, uv, 0.);
        let b = textureSampleLevel(cold, mudSampler, uv, 0.);
        return vec4f(a.r * bins[lanes - 1u], mudPrevious(uv).r, b.b * palette.y, 1.);
    }
    return mudSource(uv) + vec4f(0., 0., 0.0625, 0.);
}
