plugin Trim "Wtrm" {
    param trim: dB = 0dB in -48dB..12dB smooth 10ms;
    process {
        output = input * gain(trim);
    }
}
