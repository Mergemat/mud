struct Data { a: array<u32, 8> }
fn update(p: ptr<function, Data>, i: u32) {
    p.a[i] += 1u;
}
@group(0) @binding(0) var<storage,read_write> out: array<u32>;
@compute @workgroup_size(1)
fn main() {
    var values: Data;
    update(&values, 2u);
    let p = &values.a;
    p[1] = p[2];
    out[0] = p[1];
}
