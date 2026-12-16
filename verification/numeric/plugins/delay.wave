plugin NumericDelay "Wndl" {
    param lag: ms = 0.1953125ms in 0ms..1.75ms;
    param feedback: Float = 0 in 0..0.9;
    param mix: Float = 0.625 in 0..1;
    buffer line = 2ms;
    process {
        let echo = read(line, lag);
        let pushed = input + feedback * echo;
        write(line, pushed);
        observe wet = echo;
        observe feed = pushed;
        observe advanced = read(line, lag);
        output = (1 - mix) * input + mix * echo;
    }
}
