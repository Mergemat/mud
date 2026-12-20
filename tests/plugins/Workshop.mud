plugin Workshop "Wrks" {
    param quality "Quality": Choice = Normal { Eco=1, Normal=2, High=4 };
    oversample quality offline 4;

    include "workshop/Tools.mud";
    include "workshop/Processor.mud";

    script "mud:presets";
    script "mud:compare";
    script "mud:history";
    script "workshop/Panel.js";
    view "workshop/View.html";
}
