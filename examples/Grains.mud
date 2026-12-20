// A live granulator. Each grain plays a slice of the last half second.
plugin Grains "Grn4" {
    param size "Grain length": ms = 100ms in 20ms..160ms smooth 25ms;
    param pitch "Semitones": Float = 7 in -12..12 smooth 15ms;
    param scatter: ms = 120ms in 0ms..200ms smooth 20ms;
    param mix: Float = 0.65 in 0..1 smooth 10ms;
    buffer tape = 500ms;
    tail 500ms;

    // Each call owns a read head. Latch position and speed at the start
    // of a grain so moving a control cannot jump a playing head.
    fn head(phase: Float, start: ms, ratio: Float) -> ms {
        state previous = 1;
        state age = 0;
        state step = 0;
        let restart = phase < previous;
        previous = phase;
        step = select(restart, 1 - ratio, step);
        age = select(restart, start * samplerate, age + step);
        return age / samplerate;
    }

    // Four Hann windows offset by 1/4 cycle sum to two.
    fn window(phase: Float) -> Float {
        return 0.25 * (1 - cos(tau * phase));
    }

    process {
        let a = phasor(1 / size);
        let b = fract(a + 0.25);
        let c = fract(a + 0.50);
        let d = fract(a + 0.75);
        let ratio = exp2(pitch / 12);
        // At 2x speed a 160 ms grain needs 160 ms of headroom.
        let start = 200ms + scatter * (0.5 + 0.5 * sin(tau * phasor(2.31Hz)));
        let one = read(tape, head(a, start, ratio)) * window(a);
        let two = read(tape, head(b, start, ratio)) * window(b);
        let three = read(tape, head(c, start, ratio)) * window(c);
        let four = read(tape, head(d, start, ratio)) * window(d);
        write(tape, input);
        observe cloud = one + two + three + four;
        output = lerp(input, cloud, mix);
    }
}
