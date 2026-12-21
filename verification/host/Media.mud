plugin Media "Mdxd" { view "Media.mudx"; param level: Float = 0.5 in 0..1; process { output = sampleAt(phasor(2Hz) * 1000ms) * level; } }
