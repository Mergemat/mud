requires linear_indexing;
struct Invocation {
    @builtin(global_invocation_index) linear: u32,
    @builtin(workgroup_index) group: u32,
    @builtin(workgroup_id) coordinates: vec3u,
}
@group(0) @binding(1) var<storage, read_write> output: array<u32>;

@compute @workgroup_size(2, 3)
fn main(in: Invocation, @builtin(num_workgroups) grid: vec3u) {
    output[in.linear] = in.group + in.coordinates.x * grid.y;
}
