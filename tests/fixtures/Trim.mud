plugin Trim { code: "Tm01", view: "Trim.mudx" }

param trim = 0dB in -24dB..6dB { smooth: 15ms }

fn process(x) {
    x * gain(trim)
}
