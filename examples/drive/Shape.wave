param drive "Drive": dB = 12dB in 0dB..36dB smooth 10ms;

process {
    observe wet = tanh(input * gain(drive));
    output = wet * 0.5;
}
