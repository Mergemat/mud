plugin Facet "FctA" {
    view "View.mudx";
    param turn: Float = 0 in 0..1;
    process { output = input * (1 - 0.5 * turn); }
}
