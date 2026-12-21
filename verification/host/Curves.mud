plugin Curves "Xrc1" { param level: Float = 1 in 0..1; process { output = input * level; } }
