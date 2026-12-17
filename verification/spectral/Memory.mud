// Saving each input bin for one frame yields exactly one extra hop of delay.
plugin BinMemory "Qsmr" {
    state lastR = 0;
    state lastI = 0;
    spectral 256 {
        let previousR = lastR;
        let previousI = lastI;
        lastR = real;
        lastI = imag;
        realOut = previousR;
        imagOut = previousI;
    }
}
