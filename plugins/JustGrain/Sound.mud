// Four independent MIDI voices plus a latched audition key.
// Grain positions and scan depth share the editor's normalized file timeline.
plugin JustGrain "Grc9" {
    view "View.mudx";
    param size "Size": ms = 120ms in 30ms..240ms smooth 35ms;
    param pitch "Pitch (st)": Float = 0 in -12..12 smooth 14ms;
    param scatter "Scatter": ms = 68ms in 0ms..800ms smooth 35ms;
    param mix "Mix (%)": Float = 88 in 0..100 smooth 15ms;
    param bloom "Bloom (%)": Float = 38 in 0..100 smooth 40ms;
    param freeze "Freeze": Float = 0 in 0..1 smooth 16ms;
    param source "Sample blend": Float = 0.85 in 0..1 smooth 20ms;
    param root "Root (MIDI)": Float = 60 in 36..84;
    param timbre "Timbre (%)": Float = 45 in 0..100 smooth 24ms;
    param gate "Hold": Float = 0 in 0..1;
    param morph "Glass / Reed / Bell": Float = 0 in 0..100 smooth 24ms;
    param attack "Attack": ms = 6ms in 1ms..1000ms smooth 15ms;
    param decay "Decay": ms = 220ms in 10ms..1600ms smooth 15ms;
    param sustain "Sustain": Float = 100 in 0..100 smooth 15ms;
    param release "Release": ms = 95ms in 10ms..2000ms smooth 15ms;
    param detune "Stereo cents": Float = 3 in 0..35 smooth 15ms;
    param density "Density": Float = 100 in 5..100 smooth 60ms;
    param position "Position (%)": Float = 10 in 0..100 smooth 21ms;
    param scan "Scan depth (%)": Float = 0 in 0..100 smooth 40ms;
    param reverse "Reverse": Float = 0 in 0..1;
    param rate "LFO rate": Hz = 0.4Hz in 0.02Hz..12Hz smooth 18ms;
    param sync "Sync": Float = 0 in 0..1;
    param flutter "Vibrato cents": Float = 0 in 0..100 smooth 50ms;
    param cutoff "Filter": Hz = 18000Hz in 70Hz..18000Hz smooth 20ms;
    param resonance "Resonance": Float = 0 in 0..100 smooth 20ms;
    param sweep "LFO to cutoff": Float = 0 in 0..5 smooth 35ms;
    param drive "Drive": Float = 0 in 0..100 smooth 15ms;
    param echo "Echo": Float = 0 in 0..100 smooth 25ms;
    param gain "Output": Float = 80 in 0..100 smooth 15ms;
    param space "Space": Float = 0 in 0..100 smooth 25ms;
    param pulse "LFO to amp": Float = 0 in 0..100 smooth 20ms;
    buffer diffuserA = 12ms;
    buffer diffuserB = 19ms;
    buffer diffuserC = 28ms;
    buffer diffuserD = 35ms;
    buffer hallA = 60ms;
    buffer hallB = 70ms;
    buffer hallC = 85ms;
    buffer hallD = 100ms;
    state airA = 0;
    state airB = 0;
    state airC = 0;
    state airD = 0;
    buffer echoes = 1800ms;
    tail 30s;

    analysis {
        movement = value(lfoPhase);
        playhead = value(cursor);
        grain0 = value(read0);
        grain1 = value(read1);
        grain2 = value(read2);
        grain3 = value(read3);
        grain4 = value(read4);
        grain5 = value(read5);
        grain6 = value(read6);
        grain7 = value(read7);
        grain8 = value(read8);
        grain9 = value(read9);
    }

    fn latch(note: Float, freezeLevel: Float) -> Float {
        state held = 0;
        held = select(freezeLevel>.5 && fract(held)>0,held,note);
        return held;
    }

    fn clock(note: Float, length: ms, fill: Float, sr: Hz) -> Float {
        state prior = 0;
        state phase = 0;
        phase = select(note != prior && fract(note)>0,0,fract(phase+fill/(length*sr)));
        prior = note;
        return phase;
    }

    // Each reader captures its position and pitch once per grain. Its output
    // feeds both the sample interpolator and the editor's moving read marks.
    fn head(phase: Float, note: Float, pos: Float, speed: Float, spread: Float,
            stride: Float, duration: ms, sr: Hz) -> Float {
        state prev = 1;
        state prior = 0;
        state origin = 0;
        state point = 0;
        state age = 0;
        state step = 0;
        let launch = phase < prev || (note != prior && fract(note)>0);
        prev = phase;
        prior = note;
        point = select(launch,fract(point+stride),point);
        origin = select(launch,fract(pos+(point-.5)*spread),origin);
        step = select(launch,speed*exp2((floor(note)-60)/12)/(duration*sr),step);
        age = select(launch,0,age+1);
        return fract(origin+age*step);
    }

    fn grain(location: Float, phase: Float, fill: Float, duration: ms) -> Float {
        let amplitude = 0.5-0.5*cos(tau*min(1,phase/fill));
        let seam = min(1,min(location,1-location)*(duration/1ms));
        return sampleAt(location*duration)*amplitude*seam;
    }

    // Crossfade glass, reed and struck bell. Each note has its own ADSR.
    fn voice(note: Float, brightness: Float, spread: Float, sr: Hz, blend: Float, rise: ms, fall: ms, hold: Float, tailTime: ms, duration: ms, amount: Float,
             pos: Float, cloud: Float, granular: Float) -> Float {
        state hz = 0;
        state level = 0;
        state phase = 0;
        state shimmer = 0;
        state strike = 0;
        state prior = 0;
        let velocity = fract(note) * 2;
        let frequency = 440 * exp2((floor(note) - 69) / 12);
        let on = velocity > 0;
        let start = on && note != prior;
        prior = note;
        state age = 0;
        age = select(start, 0, min(age+1,sr*30s));
        let rising = age < sr*rise;
        let target = velocity * select(rising,1,hold);
        let ramp = select(on, select(rising,rise/4,fall/3),tailTime/3);
        hz = select(on, select(level < 0.001, frequency,
            lerp(hz, frequency, 1 - exp(-1 / (sr * 3ms)))), hz);
        level = lerp(level, target, 1 - exp(-1 / (sr * ramp)));
        strike = select(start, velocity, strike * exp(-1 / (sr * 135ms)));
        let step = hz * 1Hz / sr;
        phase = fract(phase + step);
        shimmer = fract(shimmer + step * spread);
        let p = tau * phase;
        let q = tau * shimmer;
        let color = brightness * (0.6 + 0.4 * velocity);
        let body = sin(p) + 0.23 * sin(3*p);
        let edge = 0.56 * sin(2*q) + 0.26 * sin(3*q)
                 + 0.23 * sin(5*q) * clamp(5 - 56*step,0,1)
                 + 0.13 * sin(7*p) * clamp(5 - 78*step,0,1);
        // Second layer: a reed with a short inharmonic strike and a
        // velocity-sensitive, phase-modulated body. Taper the index at high keys.
        let glass = (body + edge * (color + 0.55 * strike)) / (1 + 0.36 * color);
        state chime = 0;
        chime = fract(chime + step * 3.017);
        let index = (0.32+color*2.85+strike*1.8)*clamp(1.3-16*step,0,1);
        let reed = sin(p + index * (sin(q*2) + 0.48*strike*sin(tau*chime)))
                 + 0.34*sin(q + color*sin(p)) + 0.16*sin(3*p);
        state bell = 0;
        bell = fract(bell + step*2.733);
        let hit = sin(p + (0.14+strike*(1.35+2*color))*sin(tau*bell))
                + 0.3*strike*sin(tau*chime);
        let internal = lerp(lerp(glass,reed,min(1,blend*2)),hit,max(0,blend*2-1));
        let stepRate = (hz/261.625565)*spread;
        state direct = 0;
        direct = select(start,pos,fract(direct+stepRate/(duration*sr)));
        let plain = sampleAt(direct*duration)*min(1,min(direct,1-direct)*(duration/1ms));
        let textured = lerp(plain,granular,cloud);
        return level*lerp(0.28*internal,0.7*textured,amount);
    }

    state integrator1 = 0;
    state integrator2 = 0;
    state echoTone = 0;
    state echoTime = 0;
    state wheel = 0;
    state frozenPoint = 0;
    process {
        wheel = lerp(wheel, midiCC(1), 1 - exp(-1 / (samplerate * 15ms)));
        let brightness = min(1, timbre / 100 + wheel);
        let modulationRate = select(sync>0.5, exp2(round(log2(rate/1Hz))) / beat, rate);
        observe lfoPhase = phasor(modulationRate);
        let modulator = sin(tau*lfoPhase);
        let drift = exp2((2*channel-1)*detune/1200);
        let length = max(1ms,sampleDuration());
        let grainRate = exp2((pitch+modulator*flutter/100)/12);
        let direction = select(reverse>0.5,-grainRate,grainRate);
        let location = min(0.999999,position/100)+scan/100*modulator;
        frozenPoint = select(freeze>.5,frozenPoint,fract(location));
        observe cursor = frozenPoint;
        let width = min(1,scatter/length);
        let fill = density/100;
        let speed = direction*drift;

        let note0 = latch(midiKey(0) + midiVelocity(0)*0.5,freeze);
        let phasea0 = clock(note0,size,fill,samplerate);
        let phaseb0 = fract(phasea0+0.5);
        let h0 = head(phasea0,note0,cursor,speed,width,0.618034+0*0.0371+channel*0.055,length,samplerate);
        let h1 = head(phaseb0,note0,cursor,speed,width,0.414214+0*0.0371+channel*0.055,length,samplerate);
        observe read0 = select(fract(note0)>0 && phasea0<fill,h0,-1);
        observe read1 = select(fract(note0)>0 && phaseb0<fill,h1,-1);
        let layer0 = voice(note0,brightness,drift,samplerate,morph/100,attack,decay,sustain/100,release,
            length,source,cursor,mix/100,grain(h0,phasea0,fill,length)+grain(h1,phaseb0,fill,length));

        let note1 = latch(midiKey(1) + midiVelocity(1)*0.5,freeze);
        let phasea1 = clock(note1,size,fill,samplerate);
        let phaseb1 = fract(phasea1+0.5);
        let h2 = head(phasea1,note1,cursor,speed,width,0.618034+1*0.0371+channel*0.055,length,samplerate);
        let h3 = head(phaseb1,note1,cursor,speed,width,0.414214+1*0.0371+channel*0.055,length,samplerate);
        observe read2 = select(fract(note1)>0 && phasea1<fill,h2,-1);
        observe read3 = select(fract(note1)>0 && phaseb1<fill,h3,-1);
        let layer1 = voice(note1,brightness,drift,samplerate,morph/100,attack,decay,sustain/100,release,
            length,source,cursor,mix/100,grain(h2,phasea1,fill,length)+grain(h3,phaseb1,fill,length));

        let note2 = latch(midiKey(2) + midiVelocity(2)*0.5,freeze);
        let phasea2 = clock(note2,size,fill,samplerate);
        let phaseb2 = fract(phasea2+0.5);
        let h4 = head(phasea2,note2,cursor,speed,width,0.618034+2*0.0371+channel*0.055,length,samplerate);
        let h5 = head(phaseb2,note2,cursor,speed,width,0.414214+2*0.0371+channel*0.055,length,samplerate);
        observe read4 = select(fract(note2)>0 && phasea2<fill,h4,-1);
        observe read5 = select(fract(note2)>0 && phaseb2<fill,h5,-1);
        let layer2 = voice(note2,brightness,drift,samplerate,morph/100,attack,decay,sustain/100,release,
            length,source,cursor,mix/100,grain(h4,phasea2,fill,length)+grain(h5,phaseb2,fill,length));

        let note3 = latch(midiKey(3) + midiVelocity(3)*0.5,freeze);
        let phasea3 = clock(note3,size,fill,samplerate);
        let phaseb3 = fract(phasea3+0.5);
        let h6 = head(phasea3,note3,cursor,speed,width,0.618034+3*0.0371+channel*0.055,length,samplerate);
        let h7 = head(phaseb3,note3,cursor,speed,width,0.414214+3*0.0371+channel*0.055,length,samplerate);
        observe read6 = select(fract(note3)>0 && phasea3<fill,h6,-1);
        observe read7 = select(fract(note3)>0 && phaseb3<fill,h7,-1);
        let layer3 = voice(note3,brightness,drift,samplerate,morph/100,attack,decay,sustain/100,release,
            length,source,cursor,mix/100,grain(h6,phasea3,fill,length)+grain(h7,phaseb3,fill,length));

        let note4 = latch(select(gate >= 0.5, round(root)+0.5, 0),freeze);
        let phasea4 = clock(note4,size,fill,samplerate);
        let phaseb4 = fract(phasea4+0.5);
        let h8 = head(phasea4,note4,cursor,speed,width,0.618034+4*0.0371+channel*0.055,length,samplerate);
        let h9 = head(phaseb4,note4,cursor,speed,width,0.414214+4*0.0371+channel*0.055,length,samplerate);
        observe read8 = select(fract(note4)>0 && phasea4<fill,h8,-1);
        observe read9 = select(fract(note4)>0 && phaseb4<fill,h9,-1);
        let layer4 = voice(note4,brightness,drift,samplerate,morph/100,attack,decay,sustain/100,release,
            length,source,cursor,mix/100,grain(h8,phasea4,fill,length)+grain(h9,phaseb4,fill,length));
        observe exciter = layer0+layer1+layer2+layer3+layer4;
        let sum = tanh(exciter);
        // TPT two-pole low-pass with a continuous bypass at full bandwidth.
        let saturated = lerp(sum,tanh(sum*(1+drive*.073)),drive/100);
        let frequency = cutoff*exp2(sweep*modulator);
        let theta = pi*clamp(frequency/samplerate,0.0001,0.44);
        let g = sin(theta)/cos(theta);
        let k = 1.95-1.82*resonance/100;
        let band = (integrator1+g*(saturated-integrator2))/(1+g*(g+k));
        let low = integrator2+g*band;
        integrator1 = 2*band-integrator1;
        integrator2 = 2*low-integrator2;
        observe filteredOut = lerp(saturated,low,clamp((18000Hz-frequency)/1000Hz,0,1));

        // Dotted eighth on the left, quarter on the right. Slew tempo changes.
        let duration = clamp(beat*(0.75+0.25*channel),30ms,1799ms)*samplerate;
        echoTime = select(echoTime==0,duration,lerp(echoTime,duration,1-exp(-1/(samplerate*45ms))));
        let repeat = read(echoes,echoTime/samplerate);
        echoTone = lerp(echoTone,repeat,1-exp(-tau*3800Hz/samplerate));
        write(echoes,filteredOut+0.68*tanh(echoTone)*echo/100);
        let pulsed = filteredOut*lerp(1,0.5+0.5*modulator,pulse/100)+echoTone*echo/100;

        // Four allpasses diffuse attacks into a damped, orthogonal feedback
        // network. Different prime-like delays decorrelate the stereo sides.
        let diffA = read(diffuserA,8.41ms+channel*1.17ms);
        let diffB = read(diffuserB,13.17ms+channel*2.2ms);
        let diffC = read(diffuserC,22.57ms-channel*1.83ms);
        let diffD = read(diffuserD,30.47ms+channel*1.91ms);
        let a1 = pulsed+0.62*diffA;
        let a2 = diffA-0.62*a1+0.65*diffB;
        let a3 = diffB-0.65*a2+0.67*diffC;
        let a4 = diffC-0.67*a3+0.63*diffD;
        write(diffuserA,a1);
        write(diffuserB,a2);
        write(diffuserC,a3);
        write(diffuserD,a4);
        let diffused = diffD-0.63*a4;
        let damping = 1-exp(-tau*4900Hz/samplerate);
        airA = lerp(airA,read(hallA,47.43ms+channel*4.2ms),damping);
        airB = lerp(airB,read(hallB,59.31ms-channel*3.1ms),damping);
        airC = lerp(airC,read(hallC,73.09ms+channel*4.91ms),damping);
        airD = lerp(airD,read(hallD,91.27ms-channel*8.1ms),damping);
        let room = min(1,space/100 + bloom/500);
        let reflect = 0.26+0.10*room+0.126*bloom/100;
        write(hallA,diffused + reflect*(airA+airB+airC+airD));
        write(hallB,diffused + reflect*(airA-airB+airC-airD));
        write(hallC,diffused + reflect*(airA+airB-airC-airD));
        write(hallD,diffused + reflect*(airA-airB-airC+airD));
        let reverb = 0.29*(airA-airB+airC-airD)+0.28*diffused;
        let final = (pulsed*(1-0.65*room)+room*reverb)*gain/70;
        let excess = max(0, abs(final) - 0.89);
        let delta = excess - excess / (1 + excess / 0.11);
        output = final - select(final < 0, -delta, delta) * min(1, mix/5 + source + drive + echo);
    }
}
