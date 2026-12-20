// Cross sections of a moving surface. Draw the furthest ridge first.
// The local slope foreshortens the contour spacing on each face.
fn grain(p: vec2f) -> f32 {
    var q = fract(p.xyx * vec3f(.1031,.1030,.0973));
    q += dot(q,q.yzx+33.33);
    return fract((q.x+q.y)*q.z);
}
fn mud(uv: vec2f) -> vec4f {
    let x = uv.x;
    let y = uv.y;
    let drive = u.params[0];
    let bias = u.params[1]-.5;
    let wet = u.params[2];
    let hit = u.custom[0];
    let t = u.custom[1];
    let bass = u.custom[2];
    let haze = u.custom[3];
    let air = u.custom[4];
    let sand = grain(floor(uv*vec2f(1510.,387.)))-.5;
    let bg = mix(vec3f(.32,.064,.097),vec3f(.98,.32,.094),smoothstep(.02,.8,y));
    let sun = vec2f(.881+.022*bias,.455-.106*drive);
    let delta = (uv-sun)*vec2f(3.92,1.);
    let d = length(delta);
    let r = .287+.042*drive;
    let glow = exp(-max(d-r,0.)*5.3);
    var col = bg + vec3f(1.,.19,.023)*(.15+.19*hit)*glow;
    let disk = mix(vec3f(1.,.10,.028),vec3f(1.,.935,.59),smoothstep(.27,.8,1.-y));
    col = mix(col,disk,1.-smoothstep(r-.002,r+.002,d));
    // A dense field of illuminated strata. The three bands excite
    // different depths, while bias tilts the entire formation.
    for(var j=0; j<9; j++){
        let i = f32(j);
        let z = i/8.;
        let a = 5.8*x+z*4.+.57*sin(t*.38+1.7*z)+bias*x;
        let b = 11.*x-4.8*z+.26*t+.39*sin(a)+bass*(1.-z)*.53;
        let c = 24.*x+5.*z-.43*t+1.7*sin(a)+.35*haze;
        let e = 43.*x-8.*z+.15*t+.94*sin(b)+air*.6;
        let slope = .098*sin(a)+(.07+.039*drive)*sin(b)+.03*sin(c)+.012*sin(e);
        let crest = .62+.38*z+slope+(.16*bias)*(x-.5)-.06*bass*z;
        let h = y-crest;
        let high = .52+.48*cos(b+.8*sin(c));
        let light = .21+high*.65+.32*(1.-z)+.18*wet;
        let distance = h*(1.15+.5*sin(a)+.27*cos(c));
        let contour = 43.*distance+1.45*sin(distance*13.+b*.69)+.43*cos(e+distance*16.);
        let line = 1.-smoothstep(.04,.21,abs(fract(contour)-.5));
        let face = exp(-max(0.,h)*(8.8+7.*z));
        let rim = exp(-abs(h)*150.);
        let heat = (face*(.20+.59*line)+.69*rim)*light;
        let amber = mix(vec3f(.91,.136,.042),vec3f(1.,.55,.18),high*(1.-z)+.2*hit);
        let earth = vec3f(.065,.036,.06)+vec3f(.20,.039,.018)*(1.-z);
        let layer = earth + amber*heat + vec3f(1.,.59,.3)*rim*high*.64;
        col = mix(col,layer,smoothstep(-.002,.002,h));
    }
    col = mix(col,vec3f(.12,.05,.058),smoothstep(.97,1.12,y));
    col += sand*(.029+.13*col.r);
    return vec4f(col,1.);
}
