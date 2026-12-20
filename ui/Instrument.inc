    // Each call owns a separate oscillator and envelope.
    fn voice(key: Float, velocity: Float, rate: Hz) -> Float {
        state phase = 0;
        state gain = 0;
        let hz = 440Hz * exp2((key - 69) / 12);
        phase = fract(phase + hz / rate);
        let time = select(velocity > gain, 3ms, 25ms);
        gain = lerp(gain, velocity, 1 - exp(-1 / (rate * time)));
        return sin(tau * phase) * gain;
    }
    analysis { note = value(playing); }
    process {
        observe playing = select(midiVelocity(0) > 0, midiKey(0), -1);
        let a = voice(midiKey(0), midiVelocity(0), samplerate);
        let b = voice(midiKey(1), midiVelocity(1), samplerate);
        let c = voice(midiKey(2), midiVelocity(2), samplerate);
        let d = voice(midiKey(3), midiVelocity(3), samplerate);
        output = (a + b + c + d) * amount * 0.2;
    }
