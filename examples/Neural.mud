// Learned nonlinear feedback stage. Trained for one tick per sample at 48 kHz.
plugin Neural "Ngru" {
    model memory "neural/memory.json";
    param drive: dB = 9dB in 0dB..24dB smooth 15ms;
    param mix: Float = 0.85 in 0..1 smooth 10ms;
    param trim: dB = -3dB in -24dB..0dB smooth 15ms;
    tail 10ms;
    process {
        let driven = clamp(input * gain(drive), -4, 4);
        observe learned = memory(driven);
        output = gain(trim) * lerp(input, learned, mix);
    }
}
