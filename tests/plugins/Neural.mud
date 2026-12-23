// Learned nonlinear feedback stage. Trained for one tick per sample at 48 kHz.
plugin Neural { code: "Ngru", tail: 10ms }

params {
    drive = 9dB  in 0dB..24dB  { smooth: 15ms }
    mix   = 0.85 in 0..1
    trim  = -3dB in -24dB..0dB { smooth: 15ms }
}

state memory = model("neural/memory.json")

fn process(x) {
    let driven = clamp(x * gain(drive), -4, 4)
    let learned = tap("learned", memory.run(driven))
    gain(trim) * lerp(x, learned, mix)
}
