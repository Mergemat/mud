// A transparent stereo meter. Closing its editor suspends spectral analysis.
plugin Strata "Stra" {
    view "strata/View.mudx";
    analysis {
        history = spectrogram(output);
        curve = spectrum(output);
        level = rms(output);
        tone = peakHz(output);
        phase = correlation(output);
    }
    process { output = input; }
}
