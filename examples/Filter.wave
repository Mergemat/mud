plugin Filter "Wflt" {
    param cutoff: Hz = 1000Hz in 20Hz..20000Hz smooth 10ms;
    state y = 0;
    process {
        let pole = exp(-tau * (cutoff / samplerate));
        y = y + (1 - pole) * (input - y);
        observe residual = input - y;
        output = y;
    }
}
