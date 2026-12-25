@group(0) @binding(1) var<storage, read_write> output: array<u32>;

@compute @workgroup_size(2, 3)
fn main(@builtin(global_invocation_id) id: vec3u,
        @builtin(workgroup_id) block: vec3u,
        @builtin(num_workgroups) grid: vec3u) {
    let size = grid * vec3u(2u, 3u, 1u);
    let linear = id.x + size.x * (id.y + size.y * id.z);
    let group = block.x + grid.x * (block.y + grid.y * block.z);
    output[linear] = group + block.x * grid.y;
}
