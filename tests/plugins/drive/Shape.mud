param drive = 12dB in 0dB..36dB

fn process(x) {
    let wet = tap("wet", tanh(x * gain(drive)))
    wet * 0.5
}
