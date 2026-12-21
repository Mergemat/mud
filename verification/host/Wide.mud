plugin Wide "Wide" {
    latency 1;
    param level: Float = 0.5 in 0..1;
    state prev = 0;
    process {
        output = prev * level;
        prev = input;
    }
}
