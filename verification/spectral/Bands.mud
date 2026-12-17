// Separate edge-bin scales, and a sign change across the crossover.
plugin Bands "Qsbd" {
    spectral 1024 {
        let interior = select(frequency < 3800Hz, -0.375, 0.8125);
        mask = select(bin == 0, 0.25,
                      select(frequency == samplerate / 2, -0.5, interior));
    }
}
