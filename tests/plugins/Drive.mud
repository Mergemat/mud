plugin Drive "Qdrv" {
    param quality "Quality": Choice = High { Eco = 1, Normal = 2, High = 4, Ultra = 8 };
    oversample quality offline 8;
    include "drive/Shape.mud";
}
