// Saturate the input, soften bright peaks, then compress the result.
plugin Contour "CnT7" {
    param drive: dB = 9dB in 0dB..24dB smooth 20ms;
    param amount: Float = 0.65 in 0..1 smooth 30ms;
    param mix: Float = 1 in 0..1 smooth 15ms;

    fn saturate(x: Float, push: dB) -> Float {
        return tanh(x * gain(push));
    }

    spectral tame 2048 {
        state envelope = 0;
        let target = clamp((magnitude - 0.03) * 8, 0, 1);
        envelope = max(target, envelope * 0.92);
        mask = 1 - amount * envelope * clamp((frequency - 2000Hz) / 4000Hz, 0, 1);
    }

    fn compress(x: Float) -> Float {
        state level = 0;
        let pole = select(abs(x) > level, 4ms, 90ms);
        level = lerp(abs(x), level, exp(-1 / (samplerate * pole)));
        // Leave headroom for peaks before the detector catches up.
        return 0.8 * x / sqrt(max(1, level / 0.35));
    }

    process {
        let wet = input |> saturate(drive) |> tame |> compress;
        output = lerp(input, wet, mix);
    }
}
