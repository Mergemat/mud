struct Pair { a: vec3f, b: f32 }
@group(0) @binding(0) var<storage,read_write> bytes: buffer;
@compute @workgroup_size(1)
fn main(@builtin(global_invocation_id) id: vec3u) {
    let count = bufferLength(&bytes);
    let p = bufferArrayView<array<Pair>>(&bytes, 0, count);
    if id.x < arrayLength(p) {
        let v = (*p)[id.x];
        (*p)[id.x].a = v.a.yzx;
        (*p)[id.x].b += 1.0;
    }
}
