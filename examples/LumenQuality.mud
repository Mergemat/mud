// Lumen's quality controls, exposed in the unstyled native inspector.
// A bounce can use different settings without editing the live preset.
plugin LumenQuality "LmQ7" {
    include "lumen/Model.mud";

    param rate "Live rate": Choice = Off { Off=1, Double=2, Quad=4 };
    param window "Live FFT size": Choice = Fine { Short=512, Medium=1024, Fine=2048, Deep=4096 };
    param density "Live overlap": Choice = Normal { Normal=4, Fast=8, Dense=16 };
    param exportRate "Bounce rate": Choice = Quad { Off=1, Double=2, Quad=4 };
    param exportWindow "Bounce FFT size": Choice = Deep { Short=512, Medium=1024, Fine=2048, Deep=4096 };
    param exportDensity "Bounce overlap": Choice = Fast { Normal=4, Fast=8, Dense=16 };

    oversample rate offline exportRate;
    state reduction = 0;

    fn linked(k: Float) -> Float {
        return max(binMag(k), otherBinMag(k));
    }

    spectral window offline exportWindow overlap density offline exportDensity spread {
        // Compare the linked stereo peak to its local background, outside
        // the main lobe. Keep the detection band in Hz at every rate.
        let step = max(3, bin * 0.04);
        let floorLevel = 0.25 * (linked(bin-step) + linked(bin+step)
            + linked(bin-2*step) + linked(bin+2*step));
        let peak = max(magnitude, otherMagnitude);
        let excess = peak - floorLevel * lerp(4.5, 1.15, sensitivity);
        let distance = log2(max(frequency, 20Hz) / focus) / span;
        let weight = clamp(1 - distance * distance, 0, 1);
        let target = weight * clamp(excess / (peak + 0.00008), 0, 1);
        let attack = 1 - exp(-(hop / 9ms));
        let decay = 1 - exp(-(hop / release));
        reduction = lerp(reduction, target, select(target > reduction, attack, decay));
        mask = lerp(1, gain(-depth * reduction), mix);
    }
}
