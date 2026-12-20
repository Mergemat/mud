// Oversampled tape saturation with record and playback EQ.
plugin Silt "Sltt" {
    view "silt/View.mudx";
    oversample 4;
    param drive: dB = 12dB in 0dB..30dB smooth 15ms;
    param bias "Asymmetry": Float = 0 in -0.6..0.6 smooth 20ms;
    param mix: Float = 1 in 0..1 smooth 10ms;
    param trim: dB = 0dB in -24dB..6dB smooth 15ms;
    param wear "Wear": Float = 27 in 0..100 smooth 25ms;
    param wow "Wow": Float = 22 in 0..100 smooth 180ms;
    param flutter "Flutter": Float = 16 in 0..100 smooth 75ms;
    param hiss "Hiss": Float = 0 in 0..100 smooth 25ms;
    buffer oxide = 8ms;
    tail 180ms;
    state seedA = 1;
    state seedB = 1;
    state flutterDrift = 0;
    state belt = 0;
    state motor = 0;
    state whiteLow = 0;
    state whiteHigh = 0;
    state dc = 0;
    state treble = 0;
    state headLow = 0;
    state headBand = 0;
    state playback = 0;
    state playback2 = 0;
    state flux = 0;

    analysis {
        before = spectrum(input);
        after = spectrum(output);
        inWave = waveform(input);
        outWave = waveform(output);
        inPeak = peak(input);
        outPeak = peak(output);
    }

    // The slope of the odd polynomial reaches zero at the splice.
    // Wear introduces an earlier, rounded knee with stronger upper partials.
    fn tape(x: Float, age: Float) -> Float {
        let z = clamp(x,-1.126033,1.126033);
        let square = z*z;
        let soft = z*(1-square*(1/3-square/30));
        let compressed = tanh(x*1.42/(1+abs(x)*.85))/1.42;
        let worn = clamp(compressed,-.35,.35);
        return lerp(soft,worn,age);
    }
    process {
        let age = wear/100;
        let push = gain(drive)*.59;
        // Pre-emphasise short wavelengths going onto tape. The playback
        // poles below also attenuate newly generated high harmonics.
        treble = lerp(treble,input,1-exp(-tau*4200Hz/samplerate));
        let recorded = input + (.16+.43*age)*(input-treble);
        let field = recorded*push;
        // A fast charge and slower recovery carry recent level between cycles.
        let power = field*field;
        let memory = select(power>flux,3ms,54ms);
        flux = lerp(flux,power,1-exp(-1/(samplerate*memory)));
        let sag = 1/(1+.145*sqrt(min(.35,flux)));
        let imprint = (tape(field+bias,age)-tape(bias,age))*sag/push;
        dc = lerp(dc,imprint,1-exp(-tau*10Hz/samplerate));
        let pole = 1-exp(-tau*(17000Hz-9400Hz*age)/samplerate);
        playback = lerp(playback,imprint-dc,pole);
        playback2 = lerp(playback2,playback,pole);
        // A broad playback head resonance sits after the nonlinear stage.
        let g = tau*68Hz/samplerate;
        headLow = headLow+g*headBand;
        headBand = headBand+g*(playback2-headLow-.86*headBand);
        observe wet = (playback2+.14*headBand)*(1.34-.09*age);
        // Drive the transport from a shared stereo clock. Interpolate the
        // blended signal once so parallel playback never comb-filters.
        // A wandering belt modulates the roller phase without breaking
        // stereo coherence. Filter twice to keep read-head velocity smooth.
        seedA = (171*seedA)%30269;
        seedB = (172*seedB)%30307;
        let dirt = (seedA/30269-.5)*sqrt(samplerate/192000Hz);
        flutterDrift = lerp(flutterDrift,dirt,1-exp(-tau*19Hz/samplerate));
        belt = lerp(belt,flutterDrift,1-exp(-tau*5Hz/samplerate));
        let reel = tau*phasor(.67Hz);
        let drift = tau*phasor(.19Hz);
        let capstan = tau*phasor(7.8Hz);
        let roller = tau*phasor(13.73Hz);
        let runout = .72*sin(reel+.48*sin(drift)+.115*tanh(190*belt))+.28*sin(drift);
        let jitter = .68*sin(capstan+.44*sin(reel)+.68*tanh(140*belt))+.32*sin(roller);
        let lag = (3ms*(wow/100)*(1+runout)+.19ms*(flutter/100)*(1+jitter))*mix;
        let blend = lerp(input,wet,mix);
        write(oxide,blend);
        let played = read(oxide,lag+1/samplerate);

        // Two coprime sequences, decorrelated across the heads. Band-limit
        // at the oversampled rate and compensate the noise power for rate.
        let white = fract(seedA/30269+(1+channel)*seedB/30307)-.5;
        motor = lerp(motor,white,1-exp(-tau*82Hz/samplerate));
        whiteLow = lerp(whiteLow,white,1-exp(-tau*1830Hz/samplerate));
        whiteHigh = lerp(whiteHigh,white-.39*whiteLow+3.6*motor,1-exp(-tau*14400Hz/samplerate));
        let noise = whiteHigh*.039*(hiss/100)*(hiss/100)*sqrt(samplerate/192000Hz);
        output = (played+noise*mix)*gain(trim);
    }
}
