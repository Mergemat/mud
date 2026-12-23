plugin Trim { code: "Wtrm" }

param trim = 0dB in -48dB..12dB

fn process(x) {
    x * gain(trim)
}
