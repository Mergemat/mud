// The cubic has only one out-of-band harmonic at the tested frequencies.
plugin Drive "Osdr" {
    process {
        observe cube = input * input * input;
        output = tanh(input * 8);
    }
}
