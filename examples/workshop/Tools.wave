// No plugin globals. Every call has its own filter and envelope.
fn low(x: Float, pole: Float) -> Float {
    state y = 0;
    y = x + pole * (y - x);
    return y;
}
fn follow(x: Float, attack: Float, release: Float) -> Float {
    state envelope = 0;
    let level = abs(x);
    let pole = select(level > envelope, attack, release);
    envelope = level + pole * (envelope - level);
    return envelope;
}
fn compress(x: Float, threshold: Float) -> Float {
    let level = follow(x, exp(-1 / (samplerate * 6ms)), exp(-1 / (samplerate * 100ms)));
    return x * sqrt(threshold / max(threshold, level));
}
