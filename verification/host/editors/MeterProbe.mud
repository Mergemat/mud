plugin MeterProbe "Wmpb" {
    param fader: Float = 0.5 in 0..1;
    process { output = input * fader * (1 + channel); }
}
