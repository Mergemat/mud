plugin Workshop {
    code: "Wrks",
    oversample: quality,
    offline_oversample: 4,
    view: "workshop/View.html",
    scripts: ["mud:presets", "mud:compare", "mud:history", "workshop/Panel.js"],
}

param quality = Normal { Eco: 1, Normal: 2, High: 4 }

use "workshop/Tools.mud"
use "workshop/Processor.mud"
