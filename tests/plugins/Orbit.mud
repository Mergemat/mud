plugin Orbit "Orbt" {
    view "orbit/View.mudx";
    param drive: dB = 8dB in 0dB..24dB smooth 12ms;
    param mix: Float = 0.65 in 0..1 smooth 12ms;
    oversample 4;
    process {
        let k = gain(drive);
        output = lerp(input, tanh(input*k)/sqrt(k), mix);
    }
}
