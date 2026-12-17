plugin ActionCheck "Ac01" {
    view "Actions.tsx";
    param gainDb: dB = 0dB in -24dB..6dB;
    param mode: Choice = Clean { Clean=1, Dense=4, Hot=9 };
    process { output = input * gain(gainDb) / mode; }
}
