// Exercise libm and the full buffer budget. Creating typed views before
// prepare() grows WebAssembly memory would leave them detached in this case.
plugin MathProbe "Wmaa" {
    param tone: Hz = 300Hz in 25Hz..20000Hz smooth 21ms;
    buffer history = 60s;
    buffer history2 = 60s;
    process {
        let z = clamp(input * 0.25, -0.45, 0.45);
        let w = z + 1;
        let a = sin(z) + cos(z) + tan(z) + atan(z);
        let b = exp(z) + exp2(z) + sqrt(w) + tanh(z);
        let c = log(w) + log10(w) + log2(w) + pow(w, z);
        let d = floor(w) + ceil(w) + round(z) + fract(w);
        let e = gain(-6dB) + abs(z) + phasor(tone);
        let memory = read(history, 0.03ms);
        write(history, z);
        let memory2 = read(history2, 20ms);
        write(history2, other);
        output = lerp(memory + memory2, (a + b + c + d + e) * 0.01, 0.5);
    }
}
