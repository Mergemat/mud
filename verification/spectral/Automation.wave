// Independent stepped and smoothed controls, sampled at frame completion.
plugin FrameAutomation "Qsat" {
    param amount: Float = 0.75 in 0..1 smooth 4ms;
    param sign: Float = 1 in -1..1;
    spectral 512 {
        mask = amount * sign;
    }
}
