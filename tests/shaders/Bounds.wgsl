const capacity = 4u * 8u;
override width: u32 = 8u;
override large: bool = false;

var<workgroup> cache: array<u32, select(16u, capacity, large || width > 16u)>;
@group(0) @binding(0) var<storage, read_write> output: array<u32>;

@compute @workgroup_size(clamp(width, 1u, capacity))
fn main(@builtin(local_invocation_index) index: u32) {
    cache[index] = index + width;
    workgroupBarrier();
    output[index] = cache[index];
}
