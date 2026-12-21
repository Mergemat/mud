    // Analysis sees the unfiltered input. Only the causal EQ touches the
    // audio path. Candidates and fading tails have fixed, separate budgets.
    struct Spectral : Bank {
        struct Bell { float hz = 0, q = 4, db = 0; };
        static constexpr int limit = 24;
        struct Band {
            Bell target {};
            double z1 = 0, z2 = 0;
            double g = 0, k = 0, mix = 0, dg = 0, dk = 0, dm = 0;

            // Topology-preserving state variable peaking EQ. Interpolate
            // positive integrator and damping coefficients, never pole roots
            // or delays. At the centre the response is 1 + mix.
            void tune(Bell b, double rate, int length) noexcept {
                const double a = std::pow(10.0, b.db / 40.0);
                const double nextG = std::tan(3.141592653589793 * b.hz / rate);
                const double nextK = 1.0 / (a * b.q);
                if (!target.db) { g = nextG; k = nextK; }
                dg = (nextG - g) / length;
                dk = (nextK - k) / length;
                dm = (a*a - 1.0 - mix) / length;
                if (std::abs(z1)+std::abs(z2) < 1e-30) z1 = z2 = 0;
                target = b;
            }
            void retire(int length) noexcept {
                target.db = 0;
                dg = dk = 0;
                dm = -mix / length;
            }
            double step(double x) noexcept {
                g += dg; k += dk; mix += dm;
                const double bp = (z1 + g*(x-z2)) / (1.0 + g*(g+k));
                const double lp = z2 + g*bp;
                z1 = 2.0*bp-z1;
                z2 = 2.0*lp-z2;
                return x + mix*k*bp;
            }
        };
        struct Channel {
            Bell picks[limit] {};
            Band bands[2*limit] {};
            int count = 0, running = 0;

            void offer(Bell b, float resolution, float nyquist) noexcept {
                if (!std::isfinite(b.db) || !std::isfinite(b.q) || !b.db ||
                    !(b.hz >= 1 && b.hz < nyquist && b.q > 0)) return;
                b.db = std::clamp(b.db, -48.f, 12.f);
                b.q = std::clamp(b.q, 0.25f, 100.f);
                int weakest = 0;
                for (int i=0; i<count; ++i) {
                    // Multiple bins may nominate the same interpolated peak.
                    if (std::abs(picks[i].hz-b.hz) < 0.5f*resolution) {
                        if (std::abs(b.db)>std::abs(picks[i].db)) picks[i]=b;
                        return;
                    }
                    if (std::abs(picks[i].db)<std::abs(picks[weakest].db)) weakest=i;
                }
                if (count<limit) picks[count++]=b;
                else if (std::abs(b.db)>std::abs(picks[weakest].db)) picks[weakest]=b;
            }
            void commit(double rate, float resolution, int length) noexcept {
                // Retiring bands reached unity over the previous hop. Compact
                // without changing the order of any surviving filter states.
                int kept = 0;
                for (int i=0; i<running; ++i) {
                    if (!bands[i].target.db) continue;
                    if (kept != i) bands[kept]=bands[i];
                    ++kept;
                }
                running = kept;
                bool matched[limit] {};
                for (int j=0; j<count; ++j) {
                    const auto b = picks[j];
                    int best = -1;
                    float distance = std::max(resolution, 0.5f*b.hz/b.q);
                    for (int i=0; i<kept; ++i) {
                        const float d = std::abs(bands[i].target.hz-b.hz);
                        if (!matched[i] && d<distance) { distance=d; best=i; }
                    }
                    if (best>=0) matched[best]=true;
                    else { best=running++; bands[best]=Band{}; }
                    bands[best].tune(b,rate,length);
                }
                for (int i=0; i<kept; ++i)
                    if (!matched[i]) bands[i].retire(length);
                count = 0;
            }
            float process(double x) noexcept {
                for (int i=0; i<running; ++i) x=bands[i].step(x);
                return float(x);
            }
        } channels[2];
        void inherit(const Spectral& old) noexcept {
            Bank::inherit(old);
            // A size/overlap edit leaves the integrator rate unchanged.
            // Keep the live EQ steady until the new detector delivers a hop.
            if (n/hostSize != old.n/old.hostSize) return;
            for (int c=0; c<2; ++c) {
                auto& dst = channels[c];
                const auto& src = old.channels[c];
                for (int i=0; i<src.running; ++i) {
                    if (!src.bands[i].target.db) continue;
                    auto& b = dst.bands[dst.running++];
                    b = src.bands[i];
                    b.dg = b.dk = b.dm = 0;
                }
            }
        }
        void reset() noexcept {
            Bank::reset();
            for (auto& channel : channels) channel = Channel{};
        }
        Pair advance(float l, float r) noexcept {
            Bank::advance(l,r);
            return {channels[0].process(l),channels[1].process(r)};
        }
        void offer(const Bell* values, bool stereo, float resolution) noexcept {
            for (int c=0; c<(stereo ? 2 : 1); ++c)
                channels[c].offer(values[c],resolution,resolution*(n/2));
        }
        void commit(float rate) noexcept {
            for (auto& channel : channels) channel.commit(rate,rate/n,hop);
        }
    };
