plugin Controls "Xyqa" {
    param drive: Float = 0.5 in 0..1;
    param mix: Float = 0.25 in 0..1;
    param tone: Choice = Warm { Clean=1, Warm=4, Hot=16 };
    param power: Choice = Off { Off=0, On=1 };
    param cutoff: Hz = 1000Hz in 100Hz..2000Hz;
    param left: Float = 0 in -1..1;
    param right: Float = 0 in -1..1;
    view "View.mudx";
    process { output = input * drive; }
}
