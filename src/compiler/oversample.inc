    // Linear-phase half-bands. The even polyphase branch is a pure delay.
    // These are the first halves of the symmetric odd branches, normalized
    // for unity interpolation gain. See docs/OVERSAMPLING.md for the design.
    static constexpr float primary[32] = {
        -1.5180090486e-05f,  2.8648355510e-05f, -5.4759875638e-05f,  9.5576964668e-05f,
        -1.5652968432e-04f,  2.4430514895e-04f, -3.6698370241e-04f,  5.3416995797e-04f,
        -7.5711810496e-04f,  1.0488546686e-03f, -1.4243058395e-03f,  1.9004441565e-03f,
        -2.4964737240e-03f,  3.2340893522e-03f, -4.1378508322e-03f,  5.2357553504e-03f,
        -6.5601030365e-03f,  8.1488350406e-03f, -1.0047580115e-02f,  1.2312854640e-02f,
        -1.5017094091e-02f,  1.8256748095e-02f, -2.2165693343e-02f,  2.6938294992e-02f,
        -3.2871108502e-02f,  4.0443222970e-02f, -5.0484318286e-02f,  6.4566850662e-02f,
        -8.6070373654e-02f,  1.2379988283e-01f, -2.1007655561e-01f,  6.3591349125e-01f,
    };
    static constexpr float secondary[8] = {
        -6.9586807513e-05f,  6.3625822077e-04f, -3.1285376754e-03f,  1.0907661170e-02f,
        -3.0377596617e-02f,  7.3627963662e-02f, -1.7468906939e-01f,  6.2309288979e-01f,
    };


    // Mirroring keeps the dot product contiguous, even at each wrap. Fold
    // symmetric taps together and use four independent accumulation chains.
    template<int N>
    struct Phase {
        static_assert(N >= 4 && !(N & (N - 1)));
        float data[4 * N] {};
        unsigned pos = 0;
        void push(float v) noexcept {
            pos = (pos - 1u) & (2 * N - 1);
            data[pos] = data[pos + 2 * N] = v;
        }
        float odd(const float (&coeff)[N]) const noexcept {
            const auto* x = data + pos;
#if defined(__clang__) && defined(__aarch64__) && defined(__ARM_NEON)
            // Clang otherwise splits this reduction into two interleaved
            // pairs. Keep the same four sums in order, reversing only the
            // far end of each symmetric pair. The ring can be unaligned.
            using Float4 = float __attribute__((vector_size(16)));
            const auto load = [](const float* p) noexcept {
                Float4 v;
                std::memcpy(&v, p, sizeof(v));
                return v;
            };
            Float4 sums {};
            for (int j = 0; j < N; j += 4) {
                const auto tail = load(x + 2*N - 4 - j);
                const auto pairs = load(x + j) + __builtin_shufflevector(tail, tail, 3, 2, 1, 0);
                sums += load(coeff + j) * pairs;
            }
            return (sums[0] + sums[1]) + (sums[2] + sums[3]);
#else
            float a = 0, b = 0, c = 0, d = 0;
            for (int j = 0; j < N; j += 4) {
                a += coeff[j]   * (x[j]   + x[2*N-1-j]);
                b += coeff[j+1] * (x[j+1] + x[2*N-2-j]);
                c += coeff[j+2] * (x[j+2] + x[2*N-3-j]);
                d += coeff[j+3] * (x[j+3] + x[2*N-4-j]);
            }
            return (a + b) + (c + d);
#endif
        }
        float even() const noexcept { return data[pos + N]; }
    };

    template<int N>
    struct Decimate {
        Phase<N> history;
        float direct[N] {};
        float step(float even, float odd, const float (&coeff)[N]) noexcept {
            // Emit the value at time 2n. Its last odd input was at 2n-1.
            const auto i = history.pos & (N - 1);
            const float result = 0.5f * direct[i] + 0.5f * history.odd(coeff);
            direct[i] = even;
            history.push(odd);
            return result;
        }
    };
    static constexpr int extraStages = osFactor == 32 ? 4 : osFactor == 16 ? 3 : osFactor == 8 ? 2 : 1;
    struct Down {
        Decimate<32> first;
        Decimate<8> extra[extraStages];
    };
    struct Resampler {
        Phase<32> first;
        Phase<8> extra[extraStages];
        Down audio, observation;
    };
#ifdef WAVE_AUX_INPUT
    Resampler resampler[4];
#else
    Resampler resampler[2];
#endif
    static constexpr int osChunk = 128;
    float osAudio[2][osChunk * osFactor], osTrace[2][osChunk * osFactor];
#ifdef WAVE_AUX_INPUT
    float osSide[2][osChunk * osFactor];
#endif
    int traced = -1;

    void resetResampling() noexcept {
        for (auto& channel : resampler) channel = {};
        traced = -1;
    }

    // Each subtree consumes one lower-rate sample. The two halves must run
    // in order because they share a polyphase history at the next rate.
    template<int Factor, int Depth = 0>
    void interpolate(Resampler& r, float sample, float* dst) noexcept {
        if constexpr (Factor == 1) {
            *dst = sample;
        } else {
            auto& h = [&]() -> auto& {
                if constexpr (Depth == 0) return r.first;
                else return r.extra[Depth - 1];
            }();
            h.push(sample);
            const float odd = [&] {
                if constexpr (Depth == 0) return h.odd(primary);
                else return h.odd(secondary);
            }();
            interpolate<Factor/2, Depth+1>(r, h.even(), dst);
            interpolate<Factor/2, Depth+1>(r, clean(odd), dst + Factor/2);
        }
    }
    template<int Factor, int Depth = 0>
    float decimate(Down& d, const float* src) noexcept {
        if constexpr (Factor == 1) {
            return *src;
        } else {
            const float even = decimate<Factor/2, Depth+1>(d, src);
            const float odd = decimate<Factor/2, Depth+1>(d, src + Factor/2);
            if constexpr (Depth == 0) return clean(d.first.step(even, odd, primary));
            else return clean(d.extra[Depth-1].step(even, odd, secondary));
        }
    }

    template<bool Stereo, bool Trace, int Factor = osFactor>
    void oversampled(float* left, float* right, int frames, const float* params,
                     float* tapL, float* tapR, int tap) noexcept {
        float* const audio[2] = {left, right};
        float* const taps[2] = {tapL, tapR};
        constexpr int channels = Stereo ? 2 : 1;
        if constexpr (Trace) {
            if (traced != tap)
                for (auto& r : resampler) r.observation = {};
            traced = tap;
        } else {
            traced = -1;
        }
        for (int offset = 0; offset < frames;) {
            const int count = std::min(frames - offset, osChunk);
            for (int c = 0; c < channels; ++c)
                for (int i = 0; i < count; ++i)
                    interpolate<Factor>(resampler[c], clean(audio[c][offset+i]), osAudio[c] + Factor*i);
#ifdef WAVE_AUX_INPUT
            const auto* sideL = side[0];
            const auto* sideR = side[1];
            for (int c = 0; c < 2; ++c)
                for (int i = 0; i < count; ++i)
                    interpolate<Factor>(resampler[c+2], aux(c,offset+i), osSide[c]+Factor*i);
            setSidechain(osSide[0], osSide[1]);
#endif
            render<Stereo, Trace>(osAudio[0], Stereo ? osAudio[1] : nullptr,
                                  count * Factor, params, Trace ? osTrace[0] : nullptr,
                                  Trace && Stereo ? osTrace[1] : nullptr, tap);
            for (int c = 0; c < channels; ++c) {
                auto& r = resampler[c];
                for (int i = 0; i < count; ++i) {
                    audio[c][offset+i] = decimate<Factor>(r.audio, osAudio[c] + Factor*i);
                    if constexpr (Trace) {
                        const float v = decimate<Factor>(r.observation, osTrace[c] + Factor*i);
                        if (taps[c]) taps[c][offset+i] = v;
                    }
                }
            }
#ifdef WAVE_AUX_INPUT
            setSidechain(sideL, sideR);
#endif
            offset += count;
        }
    }
