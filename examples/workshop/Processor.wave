param split "Crossover": Hz = 600Hz in 80Hz..5000Hz smooth 15ms;
param drive "Drive": dB = 6dB in 0dB..24dB smooth 10ms;
param depth "Motion": Float = 0 in 0..1 smooth 15ms;
param route "Target": Choice = Upper { Lower=0, Upper=1 };
param mix "Mix": Float = 0.6 in 0..1 smooth 10ms;
process {
    let pole = exp(-tau * (split / samplerate));
    let bass = low(input, pole);
    let air = input - bass;
    let motion = depth * sin(tau * phasor(0.5Hz)) * 0.5;
    let bottom = compress(bass, 0.25) * (1 + (1 - route) * motion);
    let top = compress(air, 0.125) * (1 + route * motion);
    observe wet = tanh(gain(drive) * (bottom + top));
    output = lerp(input, wet, mix);
}
