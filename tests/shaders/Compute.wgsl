struct Counts {
    values: array<atomic<u32>>,
}
@group(0) @binding(0) var<storage, read_write> counts: Counts;
var<workgroup> local: array<atomic<u32>, 16>;

@compute @workgroup_size(16)
fn histogram(@builtin(local_invocation_index) index: u32) {
    atomicStore(&local[index], 0u);
    workgroupBarrier();
    let lane = index % 4u;
    atomicAdd(&local[lane], 1u);
    workgroupBarrier();
    if (index < arrayLength(&counts.values)) {
        atomicAdd(&counts.values[index], atomicLoad(&local[index]));
    }
}
