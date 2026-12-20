plugin Halo "Mhal" {
    view "halo/View.mudx";
    param drive: dB = 7dB in 0dB..24dB smooth 12ms;
    param mix: Float = 0.68 in 0..1 smooth 12ms;
    param quality: Choice = High { Eco = 1, High = 4, Ultra = 8 };
    oversample quality offline 8;
    analysis { reduction = value(attenuation); }

    process {
        let pushed = input * gain(drive);
        let wet = tanh(pushed);
        observe attenuation = abs(pushed) - abs(wet);
        output = lerp(input, wet / sqrt(gain(drive)), mix);
    }
}
