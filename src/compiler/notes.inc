    // A bounded octave search. Only the closest set bit on either side
    // can win. Masks are ordinary numeric inputs, including automation.
    template<typename... Octaves>
    static float nearestNote(float pitch, float first, Octaves... octaves) noexcept {
        const float masks[] {octaves...};
        const auto index = [](unsigned bit) {
            int n = 0;
            if (bit >= 256) { bit >>= 8; n += 8; }
            if (bit >= 16)  { bit >>= 4; n += 4; }
            if (bit >= 4)   { bit >>= 2; n += 2; }
            return n + int(bit >= 2);
        };
        const int base = int(std::min(127.f, std::max(0.f, first)) + .5f);
        const float q = std::min(127.f, std::max(0.f, pitch));
        int below = -1;
        for (int i = 0; i < int(sizeof...(octaves)); ++i) {
            const int start = base + i * 12;
            if (start > 127) break;
            unsigned bits = unsigned(std::min(4095.f, std::max(0.f, masks[i])) + .5f);
            if (start > 116) bits &= (1u << (128 - start)) - 1;
            if (!bits) continue;
            const int split = std::min(12, std::max(0, int(q) - start + 1));
            const unsigned low = bits & ((1u << split) - 1);
            if (low) below = start + index(low);
            const unsigned high = bits ^ low;
            if (high) {
                const int above = start + index(high & (0u - high));
                return float(below >= 0 && q - below < above - q ? below : above);
            }
        }
        return float(below);
    }
