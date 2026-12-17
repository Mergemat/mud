plugin Probe "Sgqa" {
    view "View.mudx";
    param gain: Float = 0.5 in 0..1;
    analysis {
        amount = value(control);
        after = spectrum(output);
        level = rms(output);
    }
    process {
        observe control = gain;
        output = input * gain;
    }
}
