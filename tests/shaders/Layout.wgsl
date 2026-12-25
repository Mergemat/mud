struct Particle {
    position: vec3f,
    mass: f32,
    @size(16) charge: f32,
    velocity: vec3f,
    age: u32,
}
@group(0) @binding(0) var<storage,read_write> particles: array<Particle>;

@compute @workgroup_size(1)
fn advance(@builtin(global_invocation_id) id: vec3u) {
    if (id.x >= arrayLength(&particles)) { return; }
    let p = particles[id.x];
    let dv = p.velocity * p.charge / p.mass;
    particles[id.x] = Particle(p.position + dv, p.mass, p.charge, p.velocity.zyx, p.age + 1u);
}
