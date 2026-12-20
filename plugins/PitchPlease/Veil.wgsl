// Light is integrated through folds of two moving sheets. The ordered
// threshold stays on the display plane as the surface travels below it.
fn hash21(p: vec2f) -> f32 {
    var q = fract(p.xyx*vec3f(.1031,.1030,.0973));
    q += dot(q, q.yzx+33.33);
    return fract((q.x+q.y)*q.z);
}
fn bayer(p: vec2u) -> f32 {
    let r = p.x ^ p.y;
    return (f32(((r & 1u)<<5u) | ((p.y & 1u)<<4u) | ((r & 2u)<<2u) |
          ((p.y & 2u)<<1u) | ((r & 4u)>>1u) | ((p.y & 4u)>>2u))+.5)/64.;
}
fn dust(s: f32) -> f32 {
    let ip = floor(s);
    let r = fract(s);
    return mix(hash21(vec2f(ip,7.)),hash21(vec2f(ip+1.,7.)),r*r*(3.-2.*r));
}
fn ripple(x: f32) -> f32 {
    let s = clamp(x*55., 0., 54.999);
    let i = 8u + u32(s);
    return mix(u.custom[i], u.custom[i+1u], fract(s));
}
fn vortex(delta: vec2f) -> vec2f {
    let q = delta*vec2f(4.17,1.);
    return vec2f(-q.y*.24,q.x)*exp(-dot(q,q)*8.);
}
fn mud(uv: vec2f) -> vec4f {
    let volume = u.custom[0];
    let bend = u.custom[1];
    let tone = u.custom[2];
    let pulse = u.custom[3];
    let origin = u.custom[4];
    let clock = u.custom[5];
    let t = u.time*.38;
    if (passInfo.index == 0u) {
        // Advect a luminous wake through a pair of counter-rotating eddies.
        // A pitch change moves the excitation, never the stored wake.
        let x = uv.x;
        let y = uv.y;
        let wave = ripple(x);
        let slope = ripple(x+.014)-ripple(x-.014);
        let wind = vec2f(.036+.07*sin(8.*x+3.*y-t),-.14-.06*cos(13.*x+t));
        let left = vortex(uv-vec2f(origin-.085,.47+.13*sin(clock)));
        let right = vortex(uv-vec2f(origin+.085,.51+.08*cos(clock)));
        let flow = wind+(left-right)*(1.4+4.*pulse+volume)+vec2f(.053*wave,.32*slope);
        let dt = min(.05,passInfo.dt);
        let past = mudPrevious(clamp(uv-flow*dt,vec2f(0.),vec2f(1.))).rg;
        var light = vec2f(0.);
        for(var j=0; j<2; j++){
            let layer = f32(j);
            let a = sin(5.6*x+2.4*layer+1.8*sin(3.6*x-.59*t)+t*.71);
            let fold = x+.049*a+.022*sin(18.*x+t+.6*layer)+.025*sin(12.*x-1.6*t)+.026*wave;
            let warp = fold+.008*wave*sin(fold*52.+t);
            let fine = dust(warp*147.-t*1.5+13.*layer);
            let mid = dust(47.*warp+2.4*t);
            let grain = .42+.46*mid+.27*fine;
            let arc = .645-.21*layer+.104*a+.056*sin(14.*fold+t)+.023*sin(31.*warp-t);
            let split = wave*(.078-.139*layer)+slope*(.045+.035*bend);
            let d = arc+split+.023*(fine-.5)-y;
            let side = exp(-abs(d)*mix(37.,7.,smoothstep(-.02,.04,d)));
            let core = exp(-abs(d)*66.);
            let threads = .52+.48*sin(261.*warp+6.*d+mid*3.+t);
            let brightness = grain*(.55+.36*volume+.57*abs(slope)+.14*threads);
            light[j] = (side*.54+core*.52+.093*exp(-abs(d)*4.))*brightness;
        }
        let wake = past*exp(-dt*vec2f(3.1,2.4));
        let ink = max(light, wake);
        return vec4f(ink,abs(slope),abs(wave));
    }
    // Ordered thresholds stay fixed to the panel while light flows through.
    let grid = vec2f(1080.,259.)/2.15;
    let cell = floor(uv*grid);
    let p = (cell+.5)/grid;
    let ink = mudSource(p);
    let shield = max(1.-smoothstep(.08,.24,p.x),smoothstep(.63,.79,p.x));
    let fade = smoothstep(.02+.25*shield,.37+.12*shield,p.y)*(1.-smoothstep(.74,.94,p.y));
    let light = clamp((ink.x+.57*ink.y+.055)*fade,0.,1.);
    let threshold = mix(bayer(vec2u(cell)),hash21(cell),.18);
    let density = mix(floor(4.*light+threshold)*.25,light,.11);
    let violet = vec3f(.54,.49,1.);
    let ice = vec3f(.45,.74,1.);
    let hue = clamp(.42+.26*(ink.x-ink.y)+.68*ink.z+.15*tone+.17*bend,0.,1.);
    let tint = mix(violet,ice,hue);
    return vec4f(mix(vec3f(.051,.052,.064),tint,density)+.16*pow(density,7.),1.);
}
