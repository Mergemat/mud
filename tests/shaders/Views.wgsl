struct Pair { a: vec3f, b: f32 }
@group(0) @binding(0) var<storage,read_write> pairs: array<Pair>;

@compute @workgroup_size(1)
fn main(@builtin(global_invocation_id) id: vec3u) {
    if id.x < arrayLength(&pairs) {
        let v = pairs[id.x];
        pairs[id.x].a = v.a.yzx;
        pairs[id.x].b += 1.0;
    }
}
