
    // The two real input channels travel in one complex FFT. Each hop uses
    // Hermitian symmetry to separate the spectra and pack them for inversion.
    // All tables and scratch storage are allocated in prepare(), never on RT.
    template<bool TrackPhase, int Reduction, int MaxDelay, int... Sizes>
    struct TransformBank {
        static constexpr int reduction = Reduction;
        bool linkedMask = true;
        std::vector<float> reduced;
        int n = 0, bins = 0, hop = 0, spacing = 0;
        int delay = 0, outputCursor = 0, slices = 0;
        int expansion = 1, synthesis = 0, densityIndex = 0;
        int firstBinStage = 2, inverseStage = 0, parts = 0;
        struct Pair { float r, i; };
        struct Bin { float r, i, m; };
        struct Bins { Bin channel[2]; };
        int cursor = 0;
        std::vector<Pair> history, overlap;
        std::vector<BinState> states;
        std::vector<Bins> source, previousFrame;
        std::vector<float> lanes;
        static constexpr int synthesisLength(int size) { return size * 7/16; }
        struct Plan {
            int size = 0;
            std::vector<float> analysis, real, imag;
            std::vector<std::uint16_t> reversed;

            // Dual windows depend only on host rate, FFT length and overlap.
            // Prepare all three here so automation never builds a table.
            std::vector<float> dual[3];
            void prepare(int length) {
                size = length;
                analysis.resize(size);
                real.resize(size);
                imag.resize(size);
                reversed.resize(size / 2);
                for (int i = 1; i < size / 2; ++i)
                    reversed[i] = std::uint16_t((reversed[i / 2] / 2) | ((i & 1) * (size / 2)));
                const double step = 6.28318530717958647692 / size;
                // Bell detection uses a later energy centre. Only the
                // resynthesis window needs a smooth slope at both ends.
                // Normalize both to N/2 for the peak convention in pack().
                double sum = 0;
                for (int k = 0; k < size; ++k) {
                    const double x = step * (k + 0.5);
                    const double sine = std::sin(0.5*x);
                    const double w = MaxDelay == 0
                        ? std::pow(sine,0.75) * ((k+0.5)/size)
                        : std::pow(sine,1.25) * (1+0.14*std::cos(x));
                    analysis[k] = float(w);
                    sum += w;
                }
                const float gain = float(0.5 * size / sum);
                for (auto& w : analysis) w *= gain;
                for (int k = 0; k < size / 2; ++k) {
                    real[size/2+k] = float(std::cos(step*k));
                    imag[size/2+k] = float(-std::sin(step*k));
                }
                // Reserve up to N/16 for computing the transform. Only
                // samples in the newest 7N/16 can reach the output in time.
                const int support = synthesisLength(size);
                if constexpr (MaxDelay > 0) for (int d=0; d<3; ++d) {
                    const int stepSize = size / (4 << d);
                    auto& w = dual[d];
                    w.resize(support);
                    // At 4x some samples have just one contributor. Keep a
                    // flat centre there. Denser hops allow progressively longer tapers.
                    const double edge = support * (2 + d) / 8.0;
                    for (int j=0; j<support; ++j) {
                        const double t = (std::min(j, support-1-j)+0.5)/edge;
                        w[j] = t>=1 ? 1.f : float(0.5-0.5*std::cos(3.141592653589793*t));
                    }
                    // Normalise the analysis/synthesis product independently
                    // at each phase of the hop, including partial overlaps.
                    for (int i=0; i<stepSize; ++i) {
                        double sum = 0;
                        for (int j=i; j<support; j+=stepSize)
                            sum += double(w[j])*analysis[size-support+j];
                        for (int j=i; j<support; j+=stepSize)
                            w[j] = float(w[j]/sum);
                    }
                }
                for (int i = size / 2 - 1; i > 0; --i) {
                    real[i] = real[2*i];
                    imag[i] = imag[2*i];
                }
            }
        } plans[sizeof...(Sizes)];
        int selected = 0, hostSize = 0;
        void prepare(int multiplier) {
            // Host rate only. Oversampling already scales both axes.
            constexpr int largest = std::max({Sizes...});
            expansion = multiplier;
            const int maxSize = largest * expansion;
            history.resize(maxSize);
            overlap.resize(MaxDelay*expansion);
            lanes.resize(2*maxSize);
            source.resize(maxSize/2+2);
            if constexpr (Reduction != 0) reduced.resize(maxSize/2+1);
            if constexpr (TrackPhase) previousFrame.resize(source.size());
            states.resize(maxSize/2+1);
            int i = 0;
            (plans[i++].prepare(Sizes*expansion), ...);
        }
        // Window length and the hop are expressed at the host rate.
        // A separate synthesis cursor absorbs padding while every mode
        // retains exactly the same host delay, including spread slices.
        void configure(int size, int density, int rate, int latency, bool spread) noexcept {
            hostSize = size * expansion;
            n = hostSize * rate;
            bins = n/2+1;
            hop = n / density;
            synthesis = synthesisLength(n);
            densityIndex = density == 4 ? 0 : density == 8 ? 1 : 2;
            // A resynthesis window leaves N/16 samples between input capture
            // and the first required output. Use 32 slots per 8192 points.
            // The last slot must finish before the next hop, even at 16x.
            parts = spread && MaxDelay && n >= 2048 ? std::max(1,n/8192) : 0;
            if (parts) {
                int bits = 0;
                for (int length = n; length > 1; length >>= 1) ++bits;
                // The first radix-2 stage runs during windowing. Subsequent
                // passes fuse two levels, with a single last level if needed.
                firstBinStage = (3 + bits/2 + 2) * parts;
                slices = 32 * parts - 1;
                inverseStage = slices - ((bits+1)/2) * parts;
                spacing = n / 16 / (slices+1);
            } else {
                // Small windows can have as few as four samples per hop.
                // Keep live bell detection on its original reaction clock.
                slices = hop < 8 ? 0 : n == 64 || hop == 8 ? 4 : n >= 8192 ? 16 : 8;
                spacing = spread && slices ? std::min(n/16, hop/2)/slices : 0;
                firstBinStage = 2;
                inverseStage = slices-1;
            }
            delay = MaxDelay ? latency*rate*expansion - slices*spacing : 0;
            selected = 0;
            while (plans[selected].size != n) ++selected;
        }
        // Preserve the detector at the same physical frequency. Extra
        // ultrasonic bins beyond the old Nyquist start at their defaults.
        void inherit(const TransformBank& previous) noexcept {
            if constexpr (!std::is_empty_v<BinState>) {
                // Mono processing may have left two different histories.
                linkedMask = previous.linkedMask;
                for (int k=0; k<bins; ++k) {
                    const int old = (k*previous.hostSize+hostSize/2)/hostSize;
                    if (old >= previous.bins) break;
                    states[k] = previous.states[old];
                }
            }
        }
        void reset() noexcept {
            cursor = outputCursor = 0;
            linkedMask = true;
            if constexpr (TrackPhase) std::fill(source.begin(),source.end(),Bins{});
            std::fill(history.begin(), history.end(), Pair{});
            std::fill(overlap.begin(), overlap.end(), Pair{});
            std::fill(states.begin(), states.end(), BinState{});
        }

        inline Pair get(int j) const noexcept { return {lanes[j], lanes[n + j]}; }
        inline Pair root(int j) const noexcept { return {plans[selected].real[j], plans[selected].imag[j]}; }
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
        // A distributed pass owns at most 8192 points. For early levels
        // this is a range of whole groups. For wider strides split the
        // independent butterflies inside one group instead.
        template<bool Inverse, int gap, int Size, int Stop, bool Split>
        void fft(int pass, int part) noexcept {
            if constexpr (gap < Size && gap < Stop) {
                constexpr int span = Split && Size > 8192 ? 8192 : Size;
                if (!Split || pass == 0) {
                    if constexpr (gap * 2 == Size) {
                        const int first = part * (span/2);
                        for (int j = first; j < first + span/2; ++j) {
                            const auto v = combine<Inverse>(get(j), get(j + gap), root(gap + j));
                            put(j, v.plus);
                            put(j + gap, v.minus);
                        }
                    } else {
                        constexpr int width = std::min(gap, span/4);
                        const int start = (part * span) & ~(4*gap-1);
                        const int offset = (part * (span/4)) & (gap-1);
                        for (int base = start; base < start + span; base += 4 * gap) {
                            const auto butterfly = [&](int i) {
                                const int j = base+i, k = gap+i;
                                const auto w = root(k);
                                const auto a = combine<Inverse>(get(j), get(j + gap), w);
                                const auto b = combine<Inverse>(get(j + 2*gap), get(j + 3*gap), w);
                                const auto c = combine<Inverse>(a.plus, b.plus, root(gap + k));
                                const auto d = combine<Inverse>(a.minus, b.minus, root(2*gap + k));
                                put(j, c.plus);
                                put(j + gap, d.plus);
                                put(j + 2*gap, c.minus);
                                put(j + 3*gap, d.minus);
                            };
                            if constexpr (width < 4) {
                                for (int i = offset; i < offset + width; ++i) butterfly(i);
                            } else {
                                // Each iteration owns one residue modulo gap in both
                                // planes. The twiddles live in separate read-only tables.
                                // Avoid conservative alias checks across adjacent groups.
#if defined(__clang__)
                                // Instrumented and scalar targets may not be able
                                // to honor a forced vectorization request.
#if (defined(__ARM_NEON) || defined(__SSE2__) || defined(__wasm_simd128__)) \
    && !__has_feature(address_sanitizer) && !__has_feature(undefined_behavior_sanitizer) \
    && !__has_feature(memory_sanitizer) && !__has_feature(thread_sanitizer)
#pragma clang loop vectorize(assume_safety) unroll(disable)
#endif
#elif defined(__GNUC__)
#pragma GCC ivdep
#endif
                                for (int i = offset; i < offset + width; ++i) butterfly(i);
                            }
                        }
                    }
                    if constexpr (Split) return;
                }
                fft<Inverse, gap*4, Size, Stop, Split>(pass-1,part);
            }
        }
        template<bool Inverse, int First, int Stop=65536, bool Split=false>
        void execute(int pass=0, int part=0) noexcept {
            if constexpr (std::max({Sizes...}) <= 16384) {
                if (expansion==4) {
                    (void)((Sizes*4 == n && (fft<Inverse,First,Sizes*4,Stop,Split>(pass,part), true)) || ...);
                    return;
                }
            }
            if constexpr (std::max({Sizes...}) <= 32768) {
                if (expansion==2) {
                    (void)((Sizes*2 == n && (fft<Inverse,First,Sizes*2,Stop,Split>(pass,part), true)) || ...);
                    return;
                }
            }
            (void)((Sizes == n && (fft<Inverse,First,Sizes,Stop,Split>(pass,part), true)) || ...);
        }
        inline Pair advance(float l, float r) noexcept {
            history[cursor] = {l, r};
            cursor = (cursor + 1) & (n - 1);
            if constexpr (MaxDelay == 0) return {l,r};
            const auto result = overlap[outputCursor];
            overlap[outputCursor] = {};
            if (++outputCursor == delay) outputCursor = 0;
            return result;
        }
        inline bool due() const noexcept { return (cursor & (hop - 1)) == 0; }

        void window(int origin, int first, int end) noexcept {
            const auto& analysis = plans[selected].analysis;
            const auto& reversed = plans[selected].reversed;
            // Inputs half a window apart are adjacent after bit reversal.
            // Window them and perform stage one before writing the FFT planes.
            for (int i = first; i < end; ++i) {
                const int j = i + n / 2;
                const auto a = history[(origin + i) & (n - 1)];
                const auto b = history[(origin + j) & (n - 1)];
                const auto v = combine<false>({a.r * analysis[i], a.i * analysis[i]},
                                              {b.r * analysis[j], b.i * analysis[j]}, {1.f, -0.f});
                const int index = reversed[i];
                const float real[2] = {v.plus.r, v.minus.r};
                const float imag[2] = {v.plus.i, v.minus.i};
                std::memcpy(lanes.data()+index, real, sizeof(real));
                std::memcpy(lanes.data()+n+index, imag, sizeof(imag));
            }
        }
        void beginForward() noexcept {
            window(cursor,0,n/2);
            execute<false,2,128>();
        }
        void unpack(int first, int end) noexcept {
            if constexpr (TrackPhase) if (!first) source.swap(previousFrame);
            const auto separate = [&](int k, int mirror, float scale) {
                const auto a = get(k), b = get(mirror);
                const float l = scale * (a.r + b.r), li = scale * (a.i - b.i);
                const float r = scale * (a.i + b.i), ri = scale * (b.r - a.r);
                source[k].channel[0] = {l, li, std::sqrt(l*l + li*li)};
                source[k].channel[1] = {r, ri, std::sqrt(r*r + ri*ri)};
            };
            // DC and Nyquist are their own mirrors. The interior has one
            // constant scale and two contiguous, opposing strides.
            if (first == 0) separate(0, 0, 1.f / float(n));
            const float scale = 2.f / float(n);
            for (int k = std::max(1, first); k < std::min(end, n/2); ++k)
                separate(k, n-k, scale);
            if (end == bins) {
                separate(n/2, n/2, 1.f / float(n));
                source[bins] = source[bins - 1]; // Interpolation guard at Nyquist.
            }
        }
        void forward() noexcept {
            execute<false,128>();
            unpack(0,bins);
        }
        void forwardSlice(int stage) noexcept {
            if (!parts) {
                if (!stage) beginForward();
                if (stage || !spacing) forward();
                return;
            }
            const int windows = 3*parts;
            const int split = firstBinStage - 2*parts;
            if (stage < windows) {
                // Read oldest pairs first. Each slice consumes more pairs
                // than advance() overwrites before the next slice.
                const int origin = (cursor - stage*spacing) & (n-1);
                window(origin, stage*(n/2)/windows, (stage+1)*(n/2)/windows);
            } else if (stage < split) {
                execute<false,2,65536,true>((stage-windows)/parts, stage%parts);
            } else {
                const int i = stage-split;
                unpack(i*bins/(2*parts), (i+1)*bins/(2*parts));
            }
        }
        void inverseSlice(int stage) noexcept {
            if (!parts) {
                if (stage == inverseStage) beginInverse();
                else inverse();
            } else if (stage < slices) {
                const int i = stage-inverseStage;
                execute<true,1,65536,true>(i/parts, i%parts);
            } else {
                synthesize();
            }
        }
        // Assign an analysis main lobe to its strongest local maximum. Share
        // the anchor across channels so panning cannot split a partial.
        float peak(int k) const noexcept {
            const auto mag = [&](int j) {
                const auto* b = source[j].channel;
                return std::max(b[0].m,b[1].m);
            };
            int center = k;
            for (int j=std::max(0,k-2); j<=std::min(bins-1,k+2); ++j)
                if (mag(j)>mag(center)) center = j;
            if (mag(center)<1e-12f) return float(k);
            if (center==0 || center==bins-1) return float(center);
            const float l=mag(center-1), m=mag(center), r=mag(center+1);
            if (l>m || r>m) return float(k);
            if (center==1 || center==bins-2) return float(center);
            // Invert the main-lobe amplitude ratio using the stronger
            // neighbour. Cubic fit to the window DTFT over [0, 0.5] bins.
            const float side = std::max(l,r);
            const float q = side/(m+side);
            const float offset = std::clamp(MaxDelay == 0
                ? ((1.0555698f*q - 1.4848274f)*q + 3.0075209f)*q - 0.7644385f
                : ((-0.255239f*q + 0.376096f)*q
                                              + 1.844087f)*q - 0.484168f, 0.f, 0.5f);
            return float(center)+(r>l ? offset : -offset);
        }
        // Unwrap the measured rotation to the cycle nearest the bin's
        // expected advance. The first frame and silent bins coast at center.
        float phaseStep(int k, int c) const noexcept {
            constexpr float tau = 6.28318530718f;
            const float expected = float(k)*float(hop)/float(n);
            const auto a = previousFrame[k].channel[c], b = source[k].channel[c];
            if (a.m<1e-12f || b.m<1e-12f) return tau*expected;
            const float angle = std::atan2(a.r*b.i-a.i*b.r,a.r*b.r+a.i*b.i);
            return angle+tau*std::round(expected-angle/tau);
        }
        template<float Bin::*Field, bool Whole>
        inline float read(float index, int c, std::uint64_t& faults, bool shared) const noexcept {
            int i;
            float fraction;
            if constexpr (Whole) {
                // Only emitted for proven finite, bounded integer indices.
                i = std::clamp(int(index), 0, n / 2);
                if constexpr (Reduction != 0 && Field == &Bin::m)
                    if (shared) return reduced[i];
                fraction = 0.f;
            } else {
                // Same boundary as clean(). Count faults for each read.
                std::uint32_t bits;
                std::memcpy(&bits, &index, sizeof(bits));
                const auto exponent = bits & 0x7f800000u;
                const bool invalid = exponent == 0x7f800000u;
                faults += std::uint64_t(invalid);
                const float finite = exponent == 0 || invalid ? 0.f : index;
                const float x = std::fmin(std::fmax(finite, 0.f), float(n / 2));
                i = int(x);
                fraction = x - float(i);
            }
            // Keep the same result for a non-finite neighbor even at weight zero.
            const float a = source[i].channel[c].*Field;
            const float b = source[i + 1].channel[c].*Field;
            const float value = a + fraction * (b - a);
            // Magnitudes are nonnegative. Downward rounding can produce
            // -0 during interpolation. Canonicalize it before paired min/max
            // so a tie cannot leak channel order through atan2 or division.
            if constexpr (Field == &Bin::m) return std::fabs(value);
            return value;
        }

        inline void pack(int k, Pair a, Pair b) noexcept {
            const auto& reversed = plans[selected].reversed;
            // Undo the one-sided peak scale, divide by N and write directly
            // in inverse FFT order. Reversing n-k complements reversed[k-1].
            if (k == 0 || k == n / 2) {
                put(k == 0 ? 0 : 1, {a.r * 0.5f, b.r * 0.5f});
            } else {
                put(reversed[k], {(a.r - b.i) * 0.25f, (a.i + b.r) * 0.25f});
                put(n - 1 - reversed[k - 1], {(a.r + b.i) * 0.25f, (b.r - a.i) * 0.25f});
            }
        }
        void beginInverse() noexcept { execute<true,1,64>(); }
        void inverse() noexcept {
            execute<true,64>();
            synthesize();
        }
        void synthesize() noexcept {
            const auto& dual = plans[selected].dual[densityIndex];
            const int offset = n-synthesis;
            // Split at the ring wrap so both spans use contiguous loads and
            // stores. This keeps the accumulation order and permits SIMD.
            const auto add = [&](int from, int count, int dest) {
                for (int i = 0; i < count; ++i) {
                    auto& v = overlap[dest + i];
                    const float w = dual[from + i];
                    v.r += w * lanes[offset + from + i];
                    v.i += w * lanes[n + offset + from + i];
                }
            };
            const int first = outputCursor < synthesis ? outputCursor + delay - synthesis : outputCursor - synthesis;
            const int span = std::min(synthesis, delay-first);
            add(0, span, first);
            add(span, synthesis-span, 0);
        }
    };
