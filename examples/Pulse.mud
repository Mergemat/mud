// Tempo-synced echo. The unit of beat is milliseconds.
// Ratio 0.75 is a dotted eighth. 0.5 is straight and 1/3 is a triplet.
plugin Pulse "Wpls" {
    param ratio: Float = 0.75 in 0.125..2;
    param manual: ms = 375ms in 10ms..2000ms smooth 25ms;
    param feedback: Float = 0.36 in 0..0.72 smooth 15ms;
    param mix: Float = 0.35 in 0..1 smooth 12ms;
    buffer line = 2s;
    tail 60s;
    process {
        let tapTime = select(hasTempo, min(2s, beat * ratio), manual);
        let echo = read(line, tapTime);
        write(line, input + echo * feedback);
        observe delayed = echo;
        output = lerp(input, echo, mix);
    }
}

