// Scale-aware pitch correction for one voice, 65–900 Hz.
plugin Chirp "Crp7" {
    view "View.mudx";
    param snap: Float = 100 in 0..100 smooth 12ms;
    param glide: ms = 32ms in 0ms..180ms smooth 20ms;
    param root: Choice = C { C=0, Db=1, D=2, Eb=3, E=4, F=5, Gb=6, G=7, Ab=8, A=9, Bb=10, B=11 };
    param scale: Choice = Chromatic { Chromatic=0, Major=1, Minor=2, Pentatonic=3 };
    param range: Choice = Auto { Auto=0, Low=1, Mid=2, High=3 };
    param tracking: Float = 50 in 0..100 smooth 15ms;
    param humanize: Float = 0 in 0..100 smooth 15ms;
    param reference: Hz = 440Hz in 415Hz..466Hz smooth 20ms;
    // One 12-bit mask per octave. The edit belongs to its key and scale.
    param link "Link octaves": Choice = Off { Off=0, On=1 };
    param edited "Edited scale": Float = 0 in 0..48;
    param keys1 "C1 to B1": Float = 4095 in 0..4095;
    param keys2 "C2 to B2": Float = 4095 in 0..4095;
    param keys3 "C3 to B3": Float = 4095 in 0..4095;
    param keys4 "C4 to B4": Float = 4095 in 0..4095;
    param keys5 "C5 to B5": Float = 4095 in 0..4095;
    param keys6 "C6 to B6": Float = 4095 in 0..4095;
    param freedom "Capture": Float = 0 in 0..100 smooth 12ms;
    param vibrato "Vibrato": Float = 0 in 0..150 smooth 20ms;
    param transpose "Transpose": Float = 0 in -12..12 smooth 18ms;
    param formant "Formant": Float = 0 in -4..4 smooth 23ms;
    param perform "MIDI target": Choice = Off { Off=0, On=1 };
    param power "Correction": Choice = On { Off=0, On=1 };
    buffer line = 64ms;
    tail 64ms;
    state sustainAge = 0;
    state anchor = 0;
    state smoothed = 0;
    state slope = 0;
    state lastCross = 0;
    state sinceTurn = 0;
    state cycles = 0;
    state travel = 0;
    state toneSlip = 0;
    state key = 0;
    state shift = 0;
    state center = 0;
    state phase = 0;
    state voice = 0;
    state leftAge = 0;
    state rightAge = 0;
    state slip = 0;
    state wet = 0;

    process {
        // Both channels follow one pitch contour. Unvoiced material stays dry.
        let mono = (input + other) * 0.5;
        let floorHz = select(range == 3, 196Hz, select(range == 2, 110Hz, 65Hz));
        let ceilHz = select(range == 1, 330Hz, select(range == 2, 550Hz, 900Hz));
        let estimate = pitchHz(mono,floorHz,ceilHz);
        let hz = max(estimate,65Hz);
        let cycle = samplerate / hz;
        let speed = 1 - exp(-1 / (samplerate * 4ms));
        observe certainty = pitchConfidence();
        let voiced = certainty > 0.96 - 0.0032 * tracking;
        voice = lerp(voice, select(voiced, 1, 0), speed);

        // Segment note attacks before smoothing. Only slow the sustained part.
        let offset = 12 * log2(hz / reference);
        let note = 69 + offset;
        let restart = voice < 0.1 || abs(note - anchor) > 0.82;
        anchor = select(restart,note,anchor);
        sustainAge = select(restart,0,min(sustainAge+1,samplerate*1s));
        let held = clamp((sustainAge-samplerate*75ms)/(samplerate*130ms),0,1);
        center = select(restart, note, lerp(center, note, 1 - exp(-1 / (samplerate * 68ms))));

        // Only pass a modulation after repeated changes of direction in
        // the singing vibrato band. A single scoop is not a vibrato cycle.
        smoothed = select(restart,note,lerp(smoothed,note,1-exp(-1/(samplerate*9ms))));
        let up = smoothed > lastCross+.045;
        let down = smoothed < lastCross-.045;
        let turn = (up && slope<0) || (down && slope>0);
        slope = select(restart,0,select(up,1,select(down,-1,slope)));
        lastCross = select(restart || turn,smoothed,select(slope>0,max(smoothed,lastCross),min(smoothed,lastCross)));
        let periodic = sinceTurn>samplerate*43ms && sinceTurn<samplerate*165ms;
        cycles = select(restart || sinceTurn>samplerate*165ms,0,select(turn,select(periodic,min(4,cycles+1),0),cycles));
        sinceTurn = select(restart || turn,0,min(sinceTurn+1,samplerate*1s));
        travel = lerp(travel,select(cycles>=2,1,0),1-exp(-1/(samplerate*22ms)));
        observe vibratoDepth = (note-center)*travel*100;
        let tune = lerp(note,center,vibrato/100*travel);
        // Nudge only the note decision towards a held key near a boundary.
        // A steady pitch eventually wins even when the onset was ambiguous.
        let anchored = voice > 0.99 && abs(tune - (69 + center)) > 0.025;
        let steer = select(anchored, clamp((key - tune) * 0.08, -0.04, 0.04), 0);
        // Rotate the interval pattern at block rate. One key is one bit.
        let pattern = select(scale==1,2741,select(scale==2,1453,select(scale==3,661,4095)));
        let rotated = pattern * exp2(root);
        let allowed = rotated % 4096 + floor(rotated/4096);
        let editedHere = round(edited) == 1 + root + scale*12;
        let nearest = nearestNote(tune+steer,24,
            select(editedHere,keys1,allowed), select(editedHere,keys2,allowed),
            select(editedHere,keys3,allowed), select(editedHere,keys4,allowed),
            select(editedHere,keys5,allowed), select(editedHere,keys6,allowed));
        let playing = perform==1 && midiVelocity(0)>0;
        let enabled = (playing || (perform==0 && nearest>=0 && abs(nearest-tune)<=12)) && power==1;
        key = select(playing,midiKey(0),nearest);
        // At zero freedom the entire scale is active. As freedom rises,
        // ease out outside each target rather than jumping between keys.
        let capture = 1-freedom/100;
        let region = clamp((capture-abs(tune-key))/.12,0,1);
        let gate = select(playing,1,lerp(1,region,min(1,freedom/10)));
        let target = select(voiced && enabled,clamp(key-tune,-12,12)*snap/100*gate,0);
        let retune = glide + held*(humanize/100)*(humanize/100)*70ms;
        shift = lerp(shift,target,1-exp(-1/max(.001,samplerate*retune)));
        observe current = select(voiced, note, 0);
        observe selected = select(voiced && enabled && snap > 0, key, 0);
        observe cents = shift * 100 * voice;
        observe deviation = select(voiced && enabled,(note-key)*100,0);
        // Pitch-synchronous overlap-add. Each grain runs at the original
        // sample rate to retain the shape of the vocal tract resonances.
        // At every output pitch mark, move the next grain by the accumulated
        // timing difference, wrapping by whole *input* periods only.
        let ratio = exp2(clamp(shift+transpose,-12,12)/12);
        let colorRate = exp2(formant/12);
        let drift = 1-colorRate;
        let next = phase + ratio / cycle;
        let wrap = next >= 1;
        let clear = voice < 0.01;
        // Split a non-integral output period at the exact wrap time.
        let remaining = select(wrap, (next - 1) * cycle / ratio * (1 - ratio), 0);
        let delta = slip + (1 - ratio) - remaining;
        // Independent within-grain speed changes the vocal envelope. A
        // positive shift needs one outgoing and one incoming grain of room.
        let margin = max(0,-drift)*2*cycle/ratio;
        let age = rightAge + delta - toneSlip - margin;
        let aligned = margin + age - floor(age / cycle) * cycle;
        phase = select(clear, 0, next - floor(next));
        slip = select(clear, 0, select(wrap, remaining, delta));
        toneSlip = select(clear,0,select(wrap,drift,toneSlip+drift));
        leftAge = select(clear,0,max(0,select(wrap,rightAge,leftAge)+drift));
        rightAge = select(clear,0,max(0,select(wrap,aligned,rightAge)+drift));
        write(line, input);
        let a = read(line, (1 + leftAge) / samplerate);
        let b = read(line, (1 + rightAge) / samplerate);
        let corrected = lerp(a, b, phase);
        wet = lerp(wet, select(voiced && enabled, 1, 0), speed);
        let active = min(1,snap+abs(transpose)*100+abs(formant)*100);
        output = select(power==0,input,lerp(input,corrected,wet*active));
    }
    analysis {
        pitch = value(current);
        target = value(selected);
        confidence = value(certainty);
        bend = value(cents);
        error = value(deviation);
        vibratoTrace = value(vibratoDepth);
    }
}
