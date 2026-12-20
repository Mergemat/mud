plugin Prism "Ywlt" {
    view "prism/View.mudx";
    param time "Time": ms = 360ms in 80ms..800ms smooth 45ms;
    param feedback "Feedback": Float = 0.4 in 0..0.78 smooth 24ms;
    param mix "Mix": Float = 0.38 in 0..1 smooth 15ms;
    buffer trail = 800ms;
    state softened = 0;
    tail 36s;

    analysis {
        level = rms(output);
        response = spectrum(output);
    }

    // Two early reflections exchange positions across the stereo field.
    // Each trip around the full delay softens the top end a little more.
    process {
        let near = read(trail, time * (0.5 + 0.25 * channel));
        let far = read(trail, time * (0.75 - 0.25 * channel));
        let last = read(trail, time);
        let pole = exp(-tau * (5200Hz / samplerate));
        softened = softened + (1 - pole) * (last - softened);
        write(trail, input + tanh(feedback * softened));
        let wet = 0.5 * near + 0.2 * far + 0.3 * last;
        output = lerp(input, wet, mix);
    }
}
