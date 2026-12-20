// A deliberately asymmetric saturator, built from scalar operations.
// The antialiasing filters and host latency come from one declaration.
plugin Silt "Sltt" {
    view "silt/View.mudx";
    oversample 4;
    param drive: dB = 12dB in 0dB..30dB smooth 15ms;
    param bias: Float = 0.23 in -0.6..0.6 smooth 20ms;
    param mix: Float = 0.78 in 0..1 smooth 10ms;
    param trim: dB = -3dB in -24dB..6dB smooth 15ms;
    state dc = 0;

    analysis {
        before = spectrum(input);
        after = spectrum(output);
        inWave = waveform(input);
        outWave = waveform(output);
        inPeak = peak(input);
        outPeak = peak(output);
    }

    fn bend(x: Float, offset: Float) -> Float {
        return tanh(x + offset) - tanh(offset);
    }
    process {
        let scale = gain(drive);
        // Bend around the bias point, then remove the slow DC component.
        let nonlinear = bend(input * scale, bias) / sqrt(scale);
        dc = dc + (1 - exp(-tau * 14Hz / samplerate)) * (nonlinear - dc);
        observe wet = nonlinear - dc;
        output = lerp(input, wet, mix) * gain(trim);
    }
}
