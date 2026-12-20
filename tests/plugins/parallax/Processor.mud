buffer line = 1s;
state memory = 0;
state dc = 0;

// Keep the loop gain bounded as the input colours the line.
fn colour(x: Float, g: Float) -> Float {
    return tanh(x * g) / sqrt(g);
}

process {
    let orbit = phasor(0.31Hz);
    let wow = sin(tau * (orbit + channel * 0.27));
    let flutter = sin(tau * phasor(3.71Hz));
    let offset = drift * (wow + 0.08 * flutter + channel * 0.7);
    let delayed = read(line, time + offset);
    let cutoff = min(tone, samplerate * 0.45);
    let pole = exp(-tau * (cutoff / samplerate));
    memory = memory + (1 - pole) * (delayed - memory);
    dc = dc + (1 - exp(-tau * (28Hz / samplerate))) * (memory - dc);
    let wet = memory - dc;
    let feed = colour(input, gain(drive));
    write(line, feed + tanh(feedback * wet));
    observe echo = delayed;
    observe returnPath = wet;
    output = lerp(input, wet, mix);
}
