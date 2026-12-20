// Scale-aware pitch correction for one voice, 65–900 Hz.
plugin PitchPlease "Crp7" {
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
    buffer source = 18ms;
    state previous = 0;
    state previous2 = 0;
    state slopePower = 0;
    state noisePower = 0;
    state hiss = 0;
    state air = 0;
    state breath = 0;
    state priorPeriod = 0;
    state centerPower = 0;
    state balance = 0;
    state residual = 0;
    state refractory = 0;
    state quiet = 0;
    buffer line = 64ms;
    tail 64ms;
    state sustainAge = 0;
    state anchor = 0;
    state smoothed = 0;
    state slope = 0;
    state lastCross = 0;
    state sinceTurn = 0;
    state extreme = 0;
    state halfCycle = 0;
    state width = 0;
    state midpoint = 0;
    state fastest = 0;
    state stillPitch = 0;
    state stillTime = 0;
    state lastPitch = 0;
    state running = 0;
    state lastAverage = 0;
    state movement = 0;
    state intent = 0;
    state cycles = 0;
    state travel = 0;
    state toneSlip = 0;
    state key = 0;
    state shift = 0;
    state center = 0;
    state frequency = 0;
    state turns = 0;
    state real = 0;
    state quad = 0;
    state phase = 0;
    state voice = 0;
    state leftAge = 0;
    state rightAge = 0;
    state slip = 0;
    state lock = 0;
    state wet = 0;
    state candidate = 0;
    state dwell = 0;

    process {
        // Both channels follow one pitch contour. Unvoiced material stays dry.
        let mono = (input + other) * 0.5;
        let floorHz = select(range == 3, 196Hz, select(range == 2, 110Hz, 65Hz));
        let ceilHz = select(range == 1, 330Hz, select(range == 2, 550Hz, 900Hz));
        // Do not let isolated broadband attacks enter either the detector
        // or the repeating buffers. Predict them from the previous cycle
        // and leave the difference on the direct path.
        let expected = read(source, max(1,priorPeriod)/samplerate);
        // A sharp change in curvature can also be a vowel or a bend.
        // Only replace a sample when the local slope and the previous
        // cycle agree on the excursion. Otherwise the predicted sample
        // itself can cause a click when the pitch is moving.
        let local = 2*previous-previous2;
        let innovation = abs(mono-local);
        let disagreement = abs(expected-local);
        let edge = sqrt(slopePower);
        let isolated = clamp((innovation-7*edge-.0001)/(4*edge+.0001),0,1);
        let agreement = clamp(2-4*disagreement/max(innovation,.0001),0,1);
        // A consonant can cut through the peak of a periodic waveform.
        // Reserve single-sample substitution for outliers that dominate
        // both the vowel level and the predicted sample itself.
        let level = sqrt(max(1e-10,centerPower));
        let prominent = clamp(innovation/max(level,abs(local))-1,0,1);
        let reject = isolated*agreement*prominent;
        let impulse = select(voice>.8 && refractory<=0,reject,0);
        refractory = select(impulse>.2,samplerate*1ms,max(0,refractory-1));
        let clean = lerp(mono,expected,impulse);
        let slopeError = clean-2*previous+previous2;
        slopePower = lerp(slopePower,slopeError*slopeError,1-exp(-1/(samplerate*6ms)));
        // Fast, scale-independent consonant detector. A bright *periodic*
        // component cancels against the previous cycle; hiss does not.
        // Use one lag for all three taps. Differencing across a pitch
        // update would turn a moving read head into a false consonant.
        let priorSlope = expected-2*read(source,(priorPeriod+1)/samplerate)+read(source,(priorPeriod+2)/samplerate);
        let rough = abs(slopeError-priorSlope);
        let scaled = rough*clamp(samplerate/48000Hz,.45,2);
        // Measure sustained aperiodic energy. One steep glottal pulse
        // must not splice unshifted harmonics into a shifted vowel.
        let errorRatio = min(1,scaled/level);
        noisePower = lerp(noisePower,errorRatio*errorRatio,1-exp(-1/(samplerate*.75ms)));
        let noise = clamp((sqrt(max(0,noisePower))-.16)*6,0,1);
        hiss = max(noise,hiss*exp(-1/(samplerate*5ms)));
        // Smooth both the amount of dry air and its rate of change.
        // An instantaneous slope change in this crossfade can tick.
        let airflow = 1-exp(-1/(samplerate*.55ms));
        air = lerp(air,hiss,airflow);
        breath = lerp(breath,air,airflow);
        previous2 = previous;
        previous = clean;
        write(source,clean);
        let estimate = pitchHz(clean,floorHz,ceilHz);
        let hz = max(estimate,65Hz);
        let cycle = samplerate / hz;
        priorPeriod = cycle;
        let speed = 1 - exp(-1 / (samplerate * 4ms));
        observe certainty = pitchConfidence();
        // A brief fall in confidence during a voiced syllable should not
        // switch to dry audio and immediately reacquire the same pitch.
        let voiced = certainty > 0.96 - 0.0032 * tracking - .06 * voice;
        voice = lerp(voice, select(voiced, 1, 0), speed);

        // Segment note attacks before smoothing. Only slow the sustained part.
        let offset = 12 * log2(hz / reference);
        let note = 69 + offset;
        // Follow the shape of complete half-cycles. Continuous vibrato can
        // cross several piano keys. A step or plateau is a new note instead.
        let moving = abs(note-stillPitch)>.004;
        stillPitch = select(moving,note,stillPitch);
        stillTime = select(moving,0,min(stillTime+1,samplerate*1s));
        let plateau = stillTime>samplerate*27ms;
        let reset = voice<.1 || abs(note-lastPitch)>.65;
        lastPitch = note;
        smoothed = select(reset,note,lerp(smoothed,note,1-exp(-1/(samplerate*10ms))));
        let up = smoothed > lastCross+.085;
        let down = smoothed < lastCross-.085;
        let turn = (up && slope<0) || (down && slope>0);
        let span = abs(lastCross-extreme);
        // The peak velocity of a sinusoid is pi/2 times its mean
        // absolute velocity. A trill spends much more time at each end.
        let smoothArc = fastest*sinceTurn < span*samplerate*10ms*2.47;
        fastest = select(turn || reset,0,max(fastest,abs(note-smoothed)));
        let validArc = smoothArc && sinceTurn>samplerate*41ms && sinceTurn<samplerate*161ms && span>.13 && span<3.7;
        let consistent = abs(sinceTurn-halfCycle)<halfCycle*.55 && span<width*2.4 && width<span*2.4;
        let expired = sinceTurn>samplerate*165ms || (cycles>=2 && sinceTurn>halfCycle*1.35);
        let escaped = cycles>=2 && abs(smoothed-midpoint)>width*.93+.24;
        let resetArc = reset || expired || escaped || !voiced || plateau;
        let continuing = cycles>=2;
        cycles = select(resetArc,0,select(turn,select(validArc,select(consistent,min(4,cycles+1),1),0),cycles));
        // Integrate in pitch space so narrow and asymmetric swings can
        // still have the same centre. Stop accumulating on a long hold.
        let average = running / max(1,sinceTurn);
        running = select(reset || turn,smoothed,select(sinceTurn<samplerate*1s,running+smoothed,running));
        let pair = (average+lastAverage)*.5;
        midpoint = select(turn && cycles>=2,select(continuing,lerp(midpoint,pair,.4),pair),midpoint);
        lastAverage = select(turn,average,lastAverage);
        extreme = select(resetArc,0,select(turn,lastCross,extreme));
        halfCycle = select(turn,select(cycles>=2,lerp(halfCycle,sinceTurn,.4),sinceTurn),halfCycle);
        width = select(turn,select(cycles>=2,lerp(width,span,.4),span),width);
        sinceTurn = select(reset || turn,1,min(sinceTurn+1,samplerate*1s));
        slope = select(reset,0,select(up,1,select(down,-1,slope)));
        lastCross = select(reset || turn,smoothed,select(slope>0,max(smoothed,lastCross),min(smoothed,lastCross)));
        let stable = cycles>=2;
        travel = select(resetArc,0,lerp(travel,select(stable,1,0),1-exp(-1/(samplerate*16ms))));
        let nearArc = cycles==1 && abs(smoothed-lastAverage)<width*.82+.1;
        let decision = select(stable,midpoint,select(nearArc,lastAverage,note));
        let newNote = reset || abs(decision-anchor)>.82;
        anchor = select(newNote,decision,anchor);
        sustainAge = select(newNote,0,min(sustainAge+1,samplerate*1s));
        let held = clamp((sustainAge-samplerate*75ms)/(samplerate*130ms),0,1);
        center = select(newNote,note,lerp(center,note,1-exp(-1/(samplerate*68ms))));
        observe vibratoDepth = (note-midpoint)*travel*100;
        // In natural mode correct the mean of a wide vibrato. A zero
        // retune time still permits a deliberately flat, hard-tuned sound.
        let natural = select(perform==1,0,clamp((glide-5ms)/15ms,0,1));
        let preserve = clamp((width-.7)*1.5,0,1)*natural;
        let expression = vibrato/100 + preserve*max(0,1-vibrato/100);
        let tune = lerp(note,midpoint,expression*travel);
        let follow = select(nearArc,lerp(note,lastAverage,natural),tune);
        let anchored = voice > .92 && abs(note-center) > .025 && !stable;
        let steer = select(anchored,clamp((key-note)*.3,-.04,.04),select(stable,clamp((key-midpoint)*.3,-.045,.045),0));
        // Rotate the interval pattern at block rate. One key is one bit.
        let pattern = select(scale==1,2741,select(scale==2,1453,select(scale==3,661,4095)));
        let rotated = pattern * exp2(root);
        let allowed = rotated % 4096 + floor(rotated/4096);
        let editedHere = round(edited) == 1 + root + scale*12;
        let nearest = nearestNote(decision+steer,24,
            select(editedHere,keys1,allowed), select(editedHere,keys2,allowed),
            select(editedHere,keys3,allowed), select(editedHere,keys4,allowed),
            select(editedHere,keys5,allowed), select(editedHere,keys6,allowed));
        let playing = perform==1 && midiVelocity(0)>0;
        let enabled = (playing || (perform==0 && nearest>=0 && abs(nearest-tune)<=12)) && power==1;
        // Reject momentary key changes during a release or boundary
        // crossing. Initial lock and explicit MIDI targets are immediate.
        dwell = select(candidate==nearest && voiced,min(dwell+1,samplerate*50ms),0);
        candidate = nearest;
        let confirm = clamp(cycle*1.5,samplerate*4ms,samplerate*9ms);
        // A shallow excursion across the midpoint is often vibrato.
        // Release the guard on a settled pitch, or a decisive crossing.
        let shallow = abs(nearest-decision)>.30 && abs(key-decision)<abs(key-nearest);
        let guard = select(shallow && !plateau && !stable && abs(key-nearest)<=2,42ms,confirm/samplerate);
        let pending = voice>.1 && key>0 && nearest>=0 && dwell<guard*samplerate;
        key = select(playing,midiKey(0),select(pending,key,nearest));
        // At zero freedom the entire scale is active. As freedom rises,
        // ease out outside each target rather than jumping between keys.
        let capture = 1-freedom/100;
        let region = clamp((capture-abs(tune-key))/.12,0,1);
        let gate = select(playing,1,lerp(1,region,min(1,freedom/10)));
        // With just one half-cycle the centre is provisional. Avoid a
        // large pull until the next turn confirms it.
        let provisional = nearArc && !playing && scale==0 && !editedHere;
        let bend = select(provisional,clamp(key-follow,-.62,.62),clamp(key-tune,-12,12));
        let target = select(voiced && enabled,bend*snap/100*gate,0);
        // Measure movement over time. A momentary change of direction
        // at the top of a scoop should not sound like a settled note.
        // Start a new syllable as moving until there is pitch history.
        let speedError = min(1,abs(note-smoothed));
        movement = select(voice<.1,.18,lerp(movement,speedError,1-exp(-1/(samplerate*18ms))));
        let movingPitch = clamp((max(movement,speedError*.7)-.035)*11,0,1);
        let flowing = max(movingPitch,travel);
        // Let a slide finish before pulling towards a tentative scale
        // target. For a confirmed vibrato follow the cycle centre.
        let protection = natural*clamp((120ms-glide)/40ms,0,1)*flowing;
        let unsettled = protection*(1-travel);
        let pull = target*(1-unsettled*.94);
        let acquire = 1 - .78*clamp((80ms-glide)/60ms,0,1)*(1-natural)*(1-held);
        let retune = glide*acquire + protection*65ms + held*(humanize/100)*(humanize/100)*70ms;
        let focus = natural*select(plateau,0,1)*8ms;
        intent = lerp(intent,pull,1-exp(-1/max(.001,samplerate*focus)));
        shift = lerp(shift,select(natural>0,intent,target),1-exp(-1/max(.001,samplerate*retune)));
        // Retain phase on a centred vowel. Hard retune and MIDI still
        // obey fractional offsets all the way down to zero.
        let fade = clamp(abs(shift)*100-1,0,1);
        let correction = shift*lerp(1,fade*fade*(3-2*fade),natural);
        observe current = select(voiced, note, 0);
        observe selected = select(voiced && enabled && snap > 0, key, 0);
        observe cents = correction * 100 * voice;
        observe deviation = select(voiced && enabled,(note-key)*100,0);
        // Pitch-synchronous overlap-add. Each grain runs at the original
        // sample rate to retain the shape of the vocal tract resonances.
        // At every output pitch mark, move the next grain by the accumulated
        // timing difference, wrapping by whole *input* periods only.
        let ratio = exp2(clamp(correction+transpose,-12,12)/12);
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
        // Track the fundamental in quadrature. Rotating it separately
        // removes the amplitude modulation of short overlapping grains
        // at large tuning intervals. Keep vocal texture in the residual.
        // The detector delivers a staircase of estimates. Slew the phase
        // derivative so an octave reclassification cannot click mid-grain.
        frequency = select(clear,1/cycle,lerp(frequency,1/cycle,1-exp(-1/(samplerate*2ms))));
        let angle = tau * frequency;
        let cs = cos(angle);
        let sn = sin(angle);
        let prediction = real*cs-quad*sn;
        let quadrature = real*sn+quad*cs;
        real = select(clear,0,prediction+(clean-prediction)*(3*frequency));
        quad = select(clear,0,quadrature);
        // Pick the winding number only at a grain boundary. Changing it
        // halfway through a note inverts the waveform at 50% overlap.
        let interval = (leftAge-rightAge)*frequency;
        turns = select(clear,0,select(wrap,round(1-colorRate/ratio-interval),turns));
        let sweep = interval+turns;
        let rotation = -leftAge*frequency+phase*sweep;
        let fundamental = real*cos(tau*rotation)-quad*sin(tau*rotation);
        let prior = real*cos(angle*leftAge)+quad*sin(angle*leftAge);
        let following = real*cos(angle*rightAge)+quad*sin(angle*rightAge);
        write(line,clean);
        let a = read(line, (1 + leftAge) / samplerate);
        let b = read(line, (1 + rightAge) / samplerate);
        // Keep the direct breath and fricatives even when a pitched vowel
        // underneath them is still locked. No crossover or lookahead.
        let texture = lerp(a-prior,b-following,phase);
        let corrected = fundamental+lerp(texture,clean-real,breath);
        // Debounce brief confidence dips before crossfading the two
        // potentially out-of-phase signals. Keep the audio path causal.
        let mixRate = 1-exp(-1/(samplerate*1.35ms));
        lock = lerp(lock,select(voiced && enabled,1,0),mixRate);
        wet = lerp(wet,lock,mixRate);
        let active = min(1,snap+abs(transpose)*100+abs(formant)*100);
        // Project the shifted mono voice back into the original pan position.
        // Uncorrelated stereo ambience and transients pass at their input time.
        let smoothPan = 1-exp(-1/(samplerate*22ms));
        centerPower = lerp(centerPower,mono*mono,smoothPan);
        let alpha = smoothPan / max(1e-12,centerPower);
        let gradient = ((input-other)*.5 - balance*mono)*mono*alpha;
        let step = gradient + residual;
        let nextBalance = clamp(balance+step,-1,1);
        residual = select(abs(nextBalance)<1,step-(nextBalance-balance),0);
        balance = nextBalance;
        let pan = 1+balance;
        quiet = select(input==0 && other==0,quiet+1,0);
        let change = pan*(corrected-clean)*wet*active;
        output = select(power==0 || quiet>=2,input,input+change);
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
