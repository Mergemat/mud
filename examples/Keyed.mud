plugin Keyed "Wkey" {
    param depth "Depth": Float = 0.8 in 0..1 smooth 5ms;
    include "workshop/Tools.mud";
    process {
        let external = max(abs(sidechain), abs(otherSidechain));
        let trigger = max(external, max(midiNote(60), midiCC(1)));
        observe control = follow(trigger, exp(-1 / (samplerate * 3ms)), exp(-1 / (samplerate * 85ms)));
        output = input * (1 - depth * min(1, control));
    }
}
