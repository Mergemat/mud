struct Pair { data: vec2u }
var<workgroup> shared_value: Pair;
var<workgroup> counter: atomic<u32>;
@group(0) @binding(0) var<storage, read_write> result: array<u32>;

@compute @workgroup_size(1)
fn main() {
    atomicStore(&counter, 37u);
    shared_value.data = vec2u(71u, 44u);
    let p = workgroupUniformLoad(&shared_value);
    result[0] = workgroupUniformLoad(&counter);
    result[1] = p.data.x;
    let zero = result[15];
    let numerator = vec4i(77, -31, i32(0x80000000u), 25);
    let denominator = vec4i(i32(zero), 6, -1, -4);
    let quotient = numerator / denominator;
    let remainder = numerator % denominator;
    for (var i = 0u; i < 4u; i++) {
        result[2u + i] = u32(quotient[i]);
        result[6u + i] = u32(remainder[i]);
    }
    result[10] = 71u / zero;
    result[11] = 71u % zero;
    result[12] = 3u << (zero + 34u);
    result[13] = 8u >> (zero + 33u);
    var v = -9;
    v /= i32(zero);
    result[14] = u32(v);
}
