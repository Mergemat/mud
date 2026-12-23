plugin Drive {
    code: "Qdrv",
    oversample: quality,
    offline_oversample: 8,
}

param quality = High { Eco: 1, Normal: 2, High: 4, Ultra: 8 }

use "drive/Shape.mud"
