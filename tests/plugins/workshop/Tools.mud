// No plugin globals. Every call site owns its own filter and envelope state.
fn low(x, pole) {
    state y = 0
    y = x + pole * (y - x)
    y
}

fn follow(x, attack, release) {
    state envelope = 0
    let level = abs(x)
    let pole = if level > envelope { attack } else { release }
    envelope = level + pole * (envelope - level)
    envelope
}

fn compress(x, threshold, ctx) {
    let level = follow(x, exp(-1 / (ctx.rate * 6ms)), exp(-1 / (ctx.rate * 100ms)))
    x * sqrt(threshold / max(threshold, level))
}
