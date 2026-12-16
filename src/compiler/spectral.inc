
    // The two real input channels travel in one complex FFT. Each hop uses
    // Hermitian symmetry to separate the spectra and pack them for inversion.
    // All tables and scratch storage are allocated in prepare(), never on RT.
    struct Spectral {
        static constexpr int n = fftSize, bins = n / 2 + 1, hop = n / 4;
        struct Pair { float r, i; };
        struct Bin { float r, i, m; };
        struct Bins { Bin channel[2]; };
        int cursor = 0;
        std::vector<Pair> history, overlap;
        std::vector<BinState> states;
        std::vector<Bins> source;
        // Four contiguous planes: real and imaginary data, then real and
        // imaginary roots. Within a stage all four have unit-stride access.
        std::vector<float> lanes, hann;
        std::vector<std::uint16_t> reversed;

        void prepare() {
            history.resize(n); overlap.resize(n);
            lanes.resize(4 * n); hann.resize(n);
            source.resize(bins + 1); states.resize(bins);
            reversed.resize(n / 2);
            reversed[0] = 0;
            for (int i = 1; i < n / 2; ++i)
                reversed[i] = std::uint16_t((reversed[i / 2] / 2) | ((i & 1) * (n / 2)));
            constexpr double step = 6.28318530717958647692 / n;
            for (int k = 0; k < n; ++k)
                hann[k] = float(0.5 - 0.5 * std::cos(step * (k + 0.5)));
            // Stage g has g roots starting at offset g. Every earlier stage
            // uses the even-numbered roots of its successor.
            for (int k = 0; k < n / 2; ++k) {
                lanes[2*n + n/2 + k] = float(std::cos(step * k));
                lanes[3*n + n/2 + k] = float(-std::sin(step * k));
            }
            for (int i = n / 2 - 1; i > 0; --i) {
                lanes[2*n + i] = lanes[2*n + 2*i];
                lanes[3*n + i] = lanes[3*n + 2*i];
            }
        }
        void reset() noexcept {
            cursor = 0;
            std::fill(history.begin(), history.end(), Pair{});
            std::fill(overlap.begin(), overlap.end(), Pair{});
            std::fill(states.begin(), states.end(), BinState{});
        }

        inline Pair get(int j) const noexcept { return {lanes[j], lanes[n + j]}; }
        inline Pair root(int j) const noexcept { return {lanes[2*n + j], lanes[3*n + j]}; }
        inline void put(int j, Pair v) noexcept { lanes[j] = v.r; lanes[n + j] = v.i; }

        struct Butterfly { Pair plus, minus; };
        template<bool Inverse>
        static inline Butterfly combine(Pair a, Pair b, Pair w) noexcept {
            const float wi = Inverse ? -w.i : w.i;
            const float x = w.r * b.r - wi * b.i;
            const float y = w.r * b.i + wi * b.r;
            return {{a.r + x, a.i + y}, {a.r - x, a.i - y}};
        }
        // Fuse adjacent radix-2 stages without changing the order of the
        // arithmetic inside a butterfly. The template fixes all loop strides.
        template<bool Inverse, int gap> void fft() noexcept {
            if constexpr (gap * 2 == n) {
                for (int j = 0; j < gap; ++j) {
                    const auto v = combine<Inverse>(get(j), get(j + gap), root(gap + j));
                    put(j, v.plus);
                    put(j + gap, v.minus);
                }
            } else {
                for (int base = 0; base < n; base += 4 * gap) {
                    for (int j = base, k = gap; j < base + gap; ++j, ++k) {
                        const auto w = root(k);
                        const auto a = combine<Inverse>(get(j), get(j + gap), w);
                        const auto b = combine<Inverse>(get(j + 2*gap), get(j + 3*gap), w);
                        const auto c = combine<Inverse>(a.plus, b.plus, root(gap + k));
                        const auto d = combine<Inverse>(a.minus, b.minus, root(2*gap + k));
                        put(j, c.plus);
                        put(j + gap, d.plus);
                        put(j + 2*gap, c.minus);
                        put(j + 3*gap, d.minus);
                    }
                }
                if constexpr (gap * 4 < n) fft<Inverse, gap * 4>();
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
            // Inputs half a window apart are adjacent after bit reversal.
            // Window them and perform stage one before writing the FFT planes.
            for (int i = 0; i < n / 2; ++i) {
                const int j = i + n / 2;
                const auto a = history[(cursor + i) & (n - 1)];
                const auto b = history[(cursor + j) & (n - 1)];
                const auto v = combine<false>({a.r * hann[i], a.i * hann[i]},
                                              {b.r * hann[j], b.i * hann[j]}, root(1));
                put(reversed[i], v.plus);
                put(reversed[i] + 1, v.minus);
            }
            fft<false, 2>();
            for (int k = 0; k < bins; ++k) {
                const auto a = get(k), b = get((n - k) & (n - 1));
                const auto scale = (k == 0 || k == n / 2 ? 1.f : 2.f) / float(n);
                const float l = scale * (a.r + b.r), li = scale * (a.i - b.i);
                const float r = scale * (a.i + b.i), ri = scale * (b.r - a.r);
                source[k].channel[0] = {l, li, std::sqrt(l*l + li*li)};
                source[k].channel[1] = {r, ri, std::sqrt(r*r + ri*ri)};
            }
            source[bins] = source[bins - 1]; // Interpolation guard at Nyquist.
        }
        template<float Bin::*Field>
        inline float read(float index, int c, std::uint64_t& faults) const noexcept {
            // Same boundary as clean(). Counting without branching lets the
            // compiler reuse clamping and interpolation work across channels.
            std::uint32_t bits;
            std::memcpy(&bits, &index, sizeof(bits));
            const auto exponent = bits & 0x7f800000u;
            const bool invalid = exponent == 0x7f800000u;
            faults += std::uint64_t(invalid);
            const float finite = exponent == 0 || invalid ? 0.f : index;
            const float x = std::fmin(std::fmax(finite, 0.f), float(n / 2));
            const int i = int(x);
            const float a = source[i].channel[c].*Field;
            const float b = source[i + 1].channel[c].*Field;
            const float value = a + (x - float(i)) * (b - a);
            // Magnitudes are nonnegative. Downward rounding can produce
            // -0 during interpolation. Canonicalize it before paired min/max
            // so a tie cannot leak channel order through atan2 or division.
            if constexpr (Field == &Bin::m) return std::fabs(value);
            return value;
        }

        inline void pack(int k, Pair a, Pair b) noexcept {
            // Undo the one-sided peak scale, divide by N and write directly
            // in inverse FFT order. Reversing n-k complements reversed[k-1].
            if (k == 0 || k == n / 2) {
                put(k == 0 ? 0 : 1, {a.r * 0.5f, b.r * 0.5f});
            } else {
                put(reversed[k], {(a.r - b.i) * 0.25f, (a.i + b.r) * 0.25f});
                put(n - 1 - reversed[k - 1], {(a.r + b.i) * 0.25f, (b.r - a.i) * 0.25f});
            }
        }
        void inverse() noexcept {
            fft<true, 1>();
            // The four overlapping squared Hann windows sum to exactly 3/2.
            // Split at the ring wrap so both spans use contiguous loads and
            // stores. This keeps the accumulation order and permits SIMD.
            const auto add = [&](int from, int count, int dest) {
                for (int i = 0; i < count; ++i) {
                    auto& v = overlap[dest + i];
                    const float w = hann[from + i] * (2.f / 3.f);
                    v.r += w * lanes[from + i];
                    v.i += w * lanes[n + from + i];
                }
            };
            add(0, n - cursor, cursor);
            add(n - cursor, cursor, 0);
        }
    } sp;
