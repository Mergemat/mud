plugin NumericGain "Wngn" {
    param level: dB = -6dB in -48dB..12dB smooth 15ms;
    process {
        output = input * gain(level);
    }
}
