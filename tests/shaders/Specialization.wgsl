const GROUP = 0u;
const ELEMS = 4u;
override width = 8;
@id(0) override enabled: bool = true;
@group(GROUP) @binding(ELEMS-3u) var<storage,read_write> result: array<f32>;
var<private> color = vec3f(1., 2., 3.);

@compute @workgroup_size(width, 2*2, 1u)
fn dispatch(@builtin(global_invocation_id) id: vec3u) {
    if enabled && id.x < arrayLength(&result) {
        result[id.x] = dot(color,vec3f(0.5));
    }
}
