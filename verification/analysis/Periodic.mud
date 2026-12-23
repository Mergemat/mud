// Example experiment for a processor that retunes sustained notes to equal temperament.
// Run with mud analyze Periodic.mud --plugin Sound.mud --plot observations.svg
// Only the known input model gives the fitted resonance shifts a reference.
measure {
    let sr = 48000;
    let time = range(3*sr)/sr;
    let fade = pow(sin(0.25*tau*min(1,min(time,3-time)*100)),2);
    for i in 0..18 {
        let f = at(list(110,440*pow(2,-17/12),220),floor(i/6));
        let fi = f*pow(2,(floor(i/3)%2*70-35)/1200);
        let centers = list(at(list(730,300,350),i%3),at(list(1150,2250,900),i%3),
                           at(list(2450,3000,2300),i%3),3500,4500);
        let h = (range(floor(5500/fi))+1)*fi;
        let r0 = pow(at(centers,0),2)-h*h;
        let r1 = pow(at(centers,1),2)-h*h;
        let r2 = pow(at(centers,2),2)-h*h;
        let r3 = pow(at(centers,3),2)-h*h;
        let r4 = pow(at(centers,4),2)-h*h;
        let levels = -db(h) - db(hypot(r0, 90*h))
            - db(hypot(r1, 110*h))
            - db(hypot(r2, 160*h))
            - db(hypot(r3, 200*h))
            - db(hypot(r4, 250*h));
        let angles = pi/2 - atan2(90*h, r0)
            - atan2(110*h, r1)
            - atan2(160*h, r2)
            - atan2(200*h, r3)
            - atan2(250*h, r4);
        let wave = sines(h,amp(levels-max(levels)),angles,3s,sr);
        let peak = wave |> abs |> max;
        let x = 0.55*fade*wave/peak |> signal(sr);
        let start = 800ms;
        let dry = x |> slice(start, start+2s);
        let wet = x |> render(64) |> slice(start, start+2s);
        let p = wet |> periodic(f, 2);
        report off_harmonic_db = p.off_harmonic_db;
        report amplitude_range_db = p.level_range_db;
        let count = floor(5000/max(f,fi));
        let a = dry |> partials(fi, count, 2);
        let b = wet |> partials(f, count, 2);
        let hbefore = mask(a.hz,a.db>max(a.db)-65);
        let lbefore = mask(a.db,a.db>max(a.db)-65);
        let before = fit(centers, centers*0.92, centers*1.08,
            center(lbefore + db(hbefore) + db(hypot(pow(at(coeff,0),2) - hbefore*hbefore, 90*hbefore))
                + db(hypot(pow(at(coeff,1),2) - hbefore*hbefore, 110*hbefore))
                + db(hypot(pow(at(coeff,2),2) - hbefore*hbefore, 160*hbefore))
                + db(hypot(pow(at(coeff,3),2) - hbefore*hbefore, 200*hbefore))
                + db(hypot(pow(at(coeff,4),2) - hbefore*hbefore, 250*hbefore))));
        let hafter = mask(b.hz,b.db>max(b.db)-65);
        let lafter = mask(b.db,b.db>max(b.db)-65);
        let after = fit(centers, centers*0.92, centers*1.08,
            center(lafter + db(hafter) + db(hypot(pow(at(coeff,0),2) - hafter*hafter, 90*hafter))
                + db(hypot(pow(at(coeff,1),2) - hafter*hafter, 110*hafter))
                + db(hypot(pow(at(coeff,2),2) - hafter*hafter, 160*hafter))
                + db(hypot(pow(at(coeff,3),2) - hafter*hafter, 200*hafter))
                + db(hypot(pow(at(coeff,4),2) - hafter*hafter, 250*hafter))));
        report fit_error_db = after.rms;
        let ratios = after.params / before.params |> slice(0, 3);
        report resonance_shift_pct = abs(ratios - 1) * 100;
        let hz = slice(b.hz,0,12);
        let ideal = -(db(hz) + db(hypot(pow(at(centers,0),2) - hz*hz, 90*hz))
                + db(hypot(pow(at(centers,1),2) - hz*hz, 110*hz))
                + db(hypot(pow(at(centers,2),2) - hz*hz, 160*hz))
                + db(hypot(pow(at(centers,3),2) - hz*hz, 200*hz))
                + db(hypot(pow(at(centers,4),2) - hz*hz, 250*hz)));
        let measured = slice(b.db,0,12);
        let measured_db = measured |> amp |> rms |> db;
        let ideal_db = ideal |> amp |> rms |> db;
        let error = measured - measured_db - ideal + ideal_db;
        report envelope_error_db = error |> abs |> mask(slice(a.db,0,12)>max(a.db)-50);
    }

    // Track frequency modulation away from the filter edges.
    for i in 0..18 {
        let f = at(list(110,220,440),floor(i/6));
        let mod = at(list(4.5,5.5,6.5),i%3);
        let depth = at(list(35,65),floor(i/3)%2);
        let hz = f*pow(2,(12+depth*sin(tau*mod*time))/1200);
        let a = signal(0.4*fade*sin(tau*cumsum(hz)/sr),sr);
        let b = a |> render(64);
        let aHz = a |> instantHz(f-30, f+30, 20) |> slice(24000, 120000, 48);
        let bHz = b |> instantHz(f-30, f+30, 20) |> slice(24000, 120000, 48);
        let u = 1200*log2(aHz/f);
        let z = 1200*log2(bHz/f);
        let phase = tau*mod*range(length(u))/1000;
        let strength = hypot(mean(u*sin(phase)),mean(u*cos(phase)));
        report modulation_retained_pct = 100*hypot(mean(z*sin(phase)),mean(z*cos(phase)))/strength;
        report contour_correlation = corr(u,z);
    }

    // Superimpose short high-frequency bursts and scan for new discontinuities.
    let bright = noise(3s) |> band(4500, 11000, 400) |> samples;
    for i in 0..6 {
        let f = at(list(110,220,440),floor(i/2))*pow(2,(i%2*70-35)/1200);
        let gate = (time>=0.6 && time<0.608) || (time>=1.2 && time<1.22)
                || (time>=1.8 && time<1.84) || (time>=2.4 && time<2.48);
        let a = signal(fade*(0.35*sin(tau*f*time)+gate*bright*0.09/rms(bright)),sr);
        let b = a |> render(64);
        let hiA = a |> band(4300, 24000, 600);
        let hiB = b |> band(4300, 24000, 600);
        for k in 0..4 {
            let s = (k+1)*600ms-5ms;
            let e = s+(at(list(8,20,40,80),k)+10)*1ms;
            let dry = hiA |> slice(s, e) |> samples |> rms;
            let wet = hiB |> slice(s, e) |> samples |> rms;
            report burst_gain_db = wet / dry |> db;
        }
        let da = a |> samples |> diff |> diff |> diff |> abs;
        let dy = b |> samples |> diff |> diff |> diff |> abs;
        report click_candidates = sum((dy>4*rollingMax(da,480)) && (dy>0.001) && (dy==rollingMax(dy,480)));
    }
    // Limit phase analysis to the interior of a single moving tone.
    for i in 0..3 {
        let f = at(list(110,220,440),i);
        let slide = min(1,max(0,(time-1.5)/0.025));
        let hz = f*pow(2,(-35+200*(1-cos(pi*slide)))/1200);
        let x = signal(0.4*fade*sin(tau*cumsum(hz)/sr),sr);
        let pitch = x |> render(64) |> instantHz(0, 24000);
        let step = pitch |> slice(7200, length(pitch)-7200) |> diff |> abs |> max;
        report max_phase_second_difference_rad = step*tau/sr;
    }
}
