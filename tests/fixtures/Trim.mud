plugin Trim "Tm01" {
    view "Trim.mudx";
    param trim: dB = 0dB in -24dB..6dB smooth 15ms;
    analysis { level = peak(output); }
    process { output = input * gain(trim); }
}
