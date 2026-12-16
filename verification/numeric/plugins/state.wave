plugin NumericState "Wnst" {
    state history = 0;
    process {
        history = 0.75 * history + 0.25 * input;
        observe filtered = history;
        output = history + (0.125 + 0.125 * channel) * other;
    }
}
