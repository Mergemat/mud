
    // The real and imaginary lanes carry two real input channels. A complex
    // forward transform splits into the two spectra by Hermitian symmetry.
    // The inverse packs them back together. All storage is prepared off RT.
    struct Spectral {
        static constexpr int n = latencySamples, bins = n / 2 + 1, hop = n / 4;
        struct Pair { float r, i; };
        struct Bin { float r, i, m; };
        struct Bins { Bin channel[2]; };
        int cursor = 0;
        std::vector<Pair> history, overlap, z, roots;
        std::vector<BinState> states;
        std::vector<Bins> source;
        std::vector<float> hann;
        std::vector<int> permutation;

        void prepare() {
            history.resize(n); overlap.resize(n); z.resize(n);
            permutation.resize(n); hann.resize(n); roots.resize(n / 2);
            source.resize(bins); states.resize(bins);
            constexpr double step = 6.28318530717958647692 / n;
            for (int k = 0; k < n; ++k) {
                permutation[k] = (permutation[k / 2] / 2) | ((k & 1) * (n / 2));
                hann[k] = float(0.5 - 0.5 * std::cos(step * (k + 0.5)));
                if (k < n / 2) roots[k] = {float(std::cos(step * k)), float(-std::sin(step * k))};
            }
        }
        void reset() noexcept {
            cursor = 0;
            std::fill(history.begin(), history.end(), Pair{});
            std::fill(overlap.begin(), overlap.end(), Pair{});
            std::fill(states.begin(), states.end(), BinState{});
        }
        template<bool Inverse> void fft() noexcept {
            for (int i = 0; i < n; ++i) {
                const int j = permutation[i];
                if (i < j) std::swap(z[i], z[j]);
            }
            for (int gap = 1; gap < n; gap *= 2) {
                const int stride = (n / 2) / gap;
                for (int base = 0; base < n; base += gap * 2) {
                    for (int j = base, k = 0; j < base + gap; ++j, k += stride) {
                        const auto a = z[j], b = z[j + gap], w = roots[k];
                        const float wi = Inverse ? -w.i : w.i;
                        const float x = w.r * b.r - wi * b.i;
                        const float y = w.r * b.i + wi * b.r;
                        z[j] = {a.r + x, a.i + y};
                        z[j + gap] = {a.r - x, a.i - y};
                    }
                }
            }
        }
        inline Pair advance(float l, float r) noexcept {
            const auto result = overlap[cursor];
            overlap[cursor] = {};
            history[cursor] = {l, r};
            cursor = (cursor + 1) & (n - 1);
            return result;
        }
        inline bool due() const noexcept { return (cursor & (hop - 1)) == 0; }

        void forward() noexcept {
            for (int i = 0; i < n; ++i) {
                const auto v = history[(cursor + i) & (n - 1)];
                z[i] = {v.r * hann[i], v.i * hann[i]};
            }
            fft<false>();
            for (int k = 0; k < bins; ++k) {
                const auto a = z[k], b = z[(n - k) & (n - 1)];
                const auto scale = (k == 0 || k == n / 2 ? 1.f : 2.f) / float(n);
                const float l = scale * (a.r + b.r), li = scale * (a.i - b.i);
                const float r = scale * (a.i + b.i), ri = scale * (b.r - a.r);
                source[k].channel[0] = {l, li, std::sqrt(l*l + li*li)};
                source[k].channel[1] = {r, ri, std::sqrt(r*r + ri*ri)};
            }
        }
        // Absolute indices, linear interpolation and clamped endpoints.
        template<float Bin::*Field>
        inline float read(float index, int c) const noexcept {
            const float x = std::clamp(index, 0.f, float(n / 2));
            const int i = int(x);
            const float a = source[i].channel[c].*Field;
            const float b = source[std::min(i + 1, n / 2)].channel[c].*Field;
            return a + (x - float(i)) * (b - a);
        }

        inline void pack(int k, Pair a, Pair b) noexcept {
            // Undo the one-sided peak scale and divide by N for the inverse.
            if (k == 0 || k == n / 2) {
                z[k] = {a.r * 0.5f, b.r * 0.5f};
            } else {
                z[k] = {(a.r - b.i) * 0.25f, (a.i + b.r) * 0.25f};
                z[n - k] = {(a.r + b.i) * 0.25f, (b.r - a.i) * 0.25f};
            }
        }
        void inverse() noexcept {
            fft<true>();
            // The four overlapping squared Hann windows sum to exactly 3/2.
            for (int i = 0; i < n; ++i) {
                auto& v = overlap[(cursor + i) & (n - 1)];
                const float w = hann[i] * (2.f / 3.f);
                v.r += w * z[i].r;
                v.i += w * z[i].i;
            }
        }
    } sp;
