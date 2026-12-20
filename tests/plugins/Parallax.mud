// Dual-mono modulated echo. The dry taps stay sample-aligned.
plugin Parallax "Wprx" {
    include "parallax/Model.mud";
    include "parallax/Processor.mud";
    view "parallax/View.html";
    tail 15s;
}
