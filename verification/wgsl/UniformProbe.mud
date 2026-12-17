plugin UniformProbe "Hvfw" {
    view "Probe.mudx";
    param amount: Float = 0.5 in 0..2;
    param mode: Choice = Medium { Low = 1, Medium = 3, High = 9 };
    process { output = input * amount; }
}
