// Reference fixture. The verifier inserts a factor after the opening brace.
plugin Probe "Ospr" {
    param mix: Float = 0.125 in 0..1 smooth 5ms;
    param gate: Float = 0 in 0..1;
    state lp = 0;
    buffer line = 12ms;
    tail 75ms;
    process {
        let pole = exp(-tau * (2300Hz / samplerate));
        lp = lp + (1 - pole) * (input - lp);
        let repeat = read(line, 10ms);
        write(line, input + repeat * 0.375);
        observe dry = input;
        observe swap = other;
        observe filter = lp;
        observe echo = repeat;
        observe ramp = mix;
        observe edge = gate;
        observe clock = samplerate / 480000Hz;
        observe tone = 0.5 * sin(tau * phasor(997Hz));
        output = input * (1 + gate);
    }
}
