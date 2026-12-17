// The luminous surface follows the engine's measured partials.
float4 mud(float2 uv, constant MUD& u) {
    float2 p = (uv - float2(.52, .5)) * float2(u.resolution.x / u.resolution.y, 1);
    float t = u.time * .28;
    float a = atan2(p.y, p.x), r = length(p);
    float power = u.live ? clamp((u.rms + 55.) / 50., 0., 1.) : 0.;
    float3 col = float3(.034, .025, .074);
    float3 ice = float3(.23, .87, 1.);
    float3 plum = float3(.84, .19, .94);
    float k = .5 + .5 * cos(a * 2. - t);
    float3 hue = mix(ice, plum, k);
    float bin = exp2(1. + 9. * (.5 + .5 * sin(a)));
    uint i = uint(bin);
    float db = mix(u.output[i], u.output[i+1], fract(bin));
    float audio = u.live ? smoothstep(-105., -12., db) : 0.;
    float rad = .284 + .032 * sin(3.*a - t) + .021 * sin(5.*a + t) + .031 * power;
    float d = r - rad - .032 * audio;
    col += hue * exp(-9. * abs(d)) * (.32 + .34 * power);
    for (int j=0;j<23;j++) {
        float z=float(j)/22.;
        float ridge = d + (.082 + .06*u.params[0]) * (z-.5)
            * cos(4.*a+z*2.7+t) + .02*sin(a*7.+z*3.8-t*2.);
        float line = max(.0008, fwidth(ridge));
        col += mix(hue, float3(1), z*z*.55) * .19 * exp(-abs(ridge)/line);
    }
    return float4(col,1.);
}
