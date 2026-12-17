plugin Level "LvK1" {
    view "level/View.mudx";
    param trim: dB = 0dB in -24dB..12dB smooth 10ms;

    process {
        output = input * gain(trim);
    }

    analysis {
        level = peak(output);
    }
}
