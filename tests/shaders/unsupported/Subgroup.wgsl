enable subgroups;
@group(0) @binding(0) var<storage, read_write> values: array<u32>;

@compute @workgroup_size(32)
fn reduce(@builtin(local_invocation_index) i: u32) {
    let packed = pack4xU8Clamp(vec4u(i, 2u, 3u, 300u));
    let v = unpack4xU8(packed);
    let sum = subgroupAdd(v.x);
    let mask = subgroupBallot(i < 8u);
    if (subgroupElect()) { values[i] = sum + mask.x; }
}
