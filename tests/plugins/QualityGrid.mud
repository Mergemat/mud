// Exercise independent live and bounce selectors with a predictable mask.
plugin QualityGrid "Qgrd" {
    param mix: Float = 1 in 0..1 smooth 10ms;
    param rate "Live rate": Choice = Off { Off=1, Double=2, Quad=4 };
    param window "Live FFT size": Choice = Fine { Short=512, Medium=1024, Fine=2048, Deep=4096 };
    param density "Live overlap": Choice = Normal { Normal=4, Fast=8, Dense=16 };
    param exportRate "Bounce rate": Choice = Quad { Off=1, Double=2, Quad=4 };
    param exportWindow "Bounce FFT size": Choice = Deep { Short=512, Medium=1024, Fine=2048, Deep=4096 };
    param exportDensity "Bounce overlap": Choice = Fast { Normal=4, Fast=8, Dense=16 };

    oversample rate offline exportRate;

    spectral cut window offline exportWindow overlap density offline exportDensity {
        mask = select(abs(frequency - 3200Hz) < 500Hz, gain(-9dB), 1);
    }
    process {
        let wet = input |> cut;
        output = lerp(input, wet, mix);
    }
}
