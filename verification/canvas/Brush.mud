plugin Brush "Brsh" {
    view "View.mudx";
    param a: Float = 0.25 in 0..1;
    param b: Float = 0.75 in 0..1;
    param mode: Choice = Mid { Low = 1, Mid = 2, High = 8 };
    process { output = input * (a + b); }
}
