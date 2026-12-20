// The horizontal coordinate is sample time. A thin section of the
// loaded file is drawn as a succession of translucent seed filaments.
fn random2(pos: vec2f) -> vec2f {
    var p = fract(pos.xyx*vec3f(.1031,.1030,.0973));
    p += dot(p,p.yzx+33.33);
    return fract((p.xx+p.yz)*p.zy);
}
fn profile(x: f32) -> f32 {
    let s = clamp(x*55.,0.,54.999);
    let k = 8u+u32(s);
    return mix(u.custom[k],u.custom[k+1u],smoothstep(0.,1.,fract(s)));
}
fn mud(uv: vec2f) -> vec4f {
    let x = (uv.x*812.-22.)/768.;
    let y = (uv.y*218.-114.)/102.;
    let t = u.custom[0];
    let position = u.custom[1];
    let distance = abs(x-position);
    let spread = .026+u.custom[2]*.33;
    let excitation = exp(-pow(min(abs(distance-1.),distance)/spread,2.));
    let volume = u.custom[3];
    let scatter = u.custom[4];
    let amp = profile(x);
    let twist = .54*sin(10.*x-.66*t)+.22*sin(29.*x+t*.75);
    let day = .5+.5*sin(9.8*x+1.7*y+t*.37+twist);
    let aqua = vec3f(.07,.88,.82);
    let periwinkle = vec3f(.48,.41,1.);
    let petal = vec3f(1.,.46,.76);
    let honey = vec3f(1.,.89,.47);
    var col = vec3f(.027,.055,.077);
    let radius = .12+.72*amp+excitation*(.12+.15*volume);
    let angle = x*13.+twist*3.+t*.36;
    let mist = exp(-abs(y)*3./radius);
    let tint = mix(mix(periwinkle,petal,day),aqua,smoothstep(-.4,.45,y));
    col += tint*mist*.31;
    // Rows projected around the file axis. Stereo-like parallax comes
    // from the depth of the helix, never from translating the timeline.
    for(var j=0;j<3;j++){
        let l = f32(j);
        let a = angle+2.095*l+.41*excitation*sin(y*4.+t);
        let side = sin(a);
        let depth = .5+.5*cos(a);
        let r = y-radius*side*.66;
        let color = mix(tint,mix(aqua,petal,day),depth*.52);
        let w = radius*(.14+.19*depth);
        let fall = exp(-abs(r)/w);
        let fringe = abs(fract(r*17./(.8+.35*depth)+x*4.+l)-.5);
        let line = 1.-smoothstep(.018,.18,fringe);
        col += color*(fall*(.12+line*.42)+.44*exp(-abs(r)*88.))*(.5+.66*depth);
    }
    // Unequal, seeded cells give separated grains at several focal depths.
    for(var k=0;k<4;k++){
        let l = f32(k);
        let pitch = 1.6+1.15*l;
        let p = vec2f(x*768.,y*102.)/pitch+vec2f(.36*t*(l+1.),0.);
        let cell = floor(p);
        let seed = random2(cell+vec2f(95.*l,37.));
        let jitter = .28*sin(vec2f(t*.51,t*.74)+6.28*seed);
        let offset = fract(p)-.5-jitter;
        let mass = exp(-dot(offset,offset)*(32.+28.*seed.y));
        let spine = radius*(.69*sin(angle+6.28*seed.x)+(.4+.6*scatter)*(seed.y-.5));
        let coverage = exp(-abs(y-spine)*3.4/radius);
        let star = mix(tint,honey,excitation*.85);
        col += star*(.7+volume*.4+excitation)*mass*coverage*2.8;
    }
    let gate = smoothstep(-.026,.018,x)*(1.-smoothstep(.982,1.026,x));
    col = mix(vec3f(.027,.055,.077),col,gate*(1.-smoothstep(.77,1.0,abs(y))));
    return vec4f(col,1.);
}
