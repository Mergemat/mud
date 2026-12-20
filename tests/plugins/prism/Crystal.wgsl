// Three beveled triangular frames around a cut octahedral core.
fn frame(p: vec3f, radius: f32, depth: f32) -> f32 {
    let side = max(-p.y, dot(vec2f(abs(p.x), p.y), vec2f(0.8660254, 0.5)));
    let d = vec2f(abs(side - radius) - 0.029, abs(p.z) - depth);
    return min(max(d.x, d.y), 0.) + length(max(d, vec2f(0.))) - 0.018;
}

fn distanceField(p: vec3f, turn: mat2x2f, spin: mat2x2f) -> f32 {
    let outer = frame(p, 0.54, 0.096);
    let q = vec3f(turn * p.xy, p.z - 0.075);
    let middle = frame(q, 0.393, 0.074);
    let r = vec3f(spin * p.xy, p.z - 0.15);
    let inner = frame(r, 0.253, 0.06);
    let diamond = (dot(abs(p - vec3f(0., 0., 0.18)), vec3f(1., 0.79, 1.)) - 0.197) * 0.577;
    return min(min(outer, middle), min(inner, diamond));
}

fn rotation(angle: f32) -> mat2x2f {
    let s = sin(angle);
    let c = cos(angle);
    return mat2x2f(c, s, -s, c);
}

fn tint(phase: f32) -> vec3f {
    return 0.55 + 0.45 * cos(phase + vec3f(0., 2.1, 4.2));
}

fn mud(uv: vec2f) -> vec4f {
    let aspect = u.resolution.x / u.resolution.y;
    let xy = (uv - 0.5) * vec2f(aspect, -1.) * 2.36;
    let energy = smoothstep(-70., -9., u.rms);
    let phase = u.time * 0.42 + u.params[0] * 3.2;
    let turn = rotation(0.14 * sin(phase) + u.params[1] * 0.18);
    let spin = rotation(-0.23 * cos(phase) - u.params[1] * 0.18);
    let tilt = rotation(0.23 * cos(phase * 0.83) - 0.18);
    let yaw = rotation(sin(phase) * 0.48 + (u.params[2] - 0.5) * 0.85);

    // Transform the ray into the prism's local coordinate system.
    let eye = vec3f(0., 0., 4.5);
    let offset = vec3f(xy.x, xy.y + 0.23, -4.5);
    var origin = vec3f(eye.x, tilt * eye.yz);
    var ray = vec3f(offset.x, tilt * offset.yz);
    let a = yaw * origin.xz;
    let b = yaw * ray.xz;
    origin = vec3f(a.x, origin.y, a.y);
    ray = normalize(vec3f(b.x, ray.y, b.y));

    // The source beam and the split spectrum sit behind the solid frames.
    let ambient = vec3f(0.027, 0.027, 0.07);
    let hue = tint(3.85 + xy.x * 0.87 + u.params[1]);
    var color = ambient + hue * 0.22 * exp(-1.6 * dot(xy, xy));
    let beam = xy.y + 0.198;
    let spread = 0.004 + max(0., xy.x) * (0.055 + energy * 0.07);
    let light = mix(vec3f(0.5, 0.9, 1.), tint(beam / spread * 3.2 + 0.7), smoothstep(-0.15, 0.3, xy.x));
    color += light * (0.35 + 0.4 * energy) * exp(-abs(beam) / spread);
    color += light * 0.085 * exp(-abs(beam) / (0.16 + spread));

    var t = 2.95;
    var p = origin + t * ray;
    var closest = 2.;
    for (var i = 0; i < 70; i++) {
        p = origin + t * ray;
        let d = distanceField(p, turn, spin);
        closest = min(closest, d);
        if (d < 0.0012 || t > 6.) { break; }
        t += d;
    }
    if (closest < 0.0012) {
        let h = vec2f(0.002, 0.);
        let normal = normalize(vec3f(
            distanceField(p + h.xyy, turn, spin) - distanceField(p - h.xyy, turn, spin),
            distanceField(p + h.yxy, turn, spin) - distanceField(p - h.yxy, turn, spin),
            distanceField(p + h.yyx, turn, spin) - distanceField(p - h.yyx, turn, spin)
        ));
        let r = reflect(ray, normal);
        let edge = pow(1. - saturate(dot(-ray, normal)), 2.);
        let stripe = 0.5 + 0.5 * sin(5. * r.x + 4. * r.y + p.y * 5. + phase);
        let gloss = pow(stripe, 5.);
        let metal = tint(3.4 * p.x + 1.7 * p.y + 2.5 * r.z + phase * 0.4);
        color = metal * (0.25 + stripe * 0.5 + 0.55 * edge);
        color += (vec3f(0.6, 0.7, 0.84) + metal * 0.46) * (gloss * 0.58 + edge * 0.48);
        color += (0.15 + energy * 0.55) * light * exp(-abs(beam) * 36.);
    } else {
        color += hue * (0.12 + energy * 0.2) * exp(-max(0., closest) * 19.);
    }
    return vec4f(color, 1.);
}
