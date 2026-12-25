@id(3) override width: u32 = 8u;
var<workgroup> scratch: array<u32, width>;
@group(0) @binding(0) var<storage, read_write> output: array<u32>;

@compute @workgroup_size(width)
fn main(@builtin(local_invocation_index) lane: u32) {
    scratch[lane] = lane + 1u;
    workgroupBarrier();
    output[lane] = scratch[width - 1u - lane];
}
