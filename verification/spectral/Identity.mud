// Maximum-size transform and deliberately unrelated stereo inputs.
plugin LongIdentity "Qsid" {
    spectral 8192 {
        realOut = real;
        imagOut = imag;
    }
}
