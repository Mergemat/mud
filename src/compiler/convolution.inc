    // Direct first 64 taps. Each tail tier covers taps [2B,8B), then
    // quadruples B. This leaves an entire block to transform input, multiply
    // by previous IR partitions and invert before the first result is due.
    struct Convolver {
        struct Complex {
            float r, i;
            Complex operator+(Complex y) const noexcept { return {r+y.r, i+y.i}; }
            Complex operator-(Complex y) const noexcept { return {r-y.r, i-y.i}; }
            Complex operator*(Complex y) const noexcept { return {r*y.r-i*y.i, r*y.i+i*y.r}; }
        };

        struct Tier {
            int block = 0, n = 0, parts = 0, levels = 0;
            int cursor = 0, head = 0, ready = 0, dst = 0, job = 0;
            std::vector<Complex> roots, spectra, history, output;

            // Forward DIF and inverse DIT share the same permuted spectrum.
            // A tile is 16 butterflies. No separate bit-reversal pass.
            template<bool Inverse>
            void tile(Complex* x, int half, int offset) const noexcept {
                const int chunk = std::min(half,16);
                for (int i=offset; i<offset+16; i+=chunk) {
                    const int k = i & (half-1);
                    Complex* a = x + 2*i - k;
                    Complex* b = a + half;
                    for (int j=0; j<chunk; ++j) {
                        const auto w = roots[half+k+j];
                        const auto u = a[j];
                        if constexpr (Inverse) {
                            const auto v = b[j]*Complex{w.r,-w.i};
                            a[j] = u+v;
                            b[j] = u-v;
                        } else {
                            const auto v = b[j];
                            a[j] = u+v;
                            b[j] = (u-v)*w;
                        }
                    }
                }
            }
            void prepare(const std::vector<float>& ir, int size) {
                block = size;
                n = block*2;
                parts = std::min(6,(int(ir.size())-2*block+block-1)/block);
                roots.resize(n);
                spectra.assign(parts*n, {});
                history.resize((parts+1)*n);
                output.resize(3*n);
                levels = 0;
                for (int half=1; half<=block; half*=2) {
                    ++levels;
                    for (int k=0; k<half; ++k) {
                        const double phi = -3.141592653589793*k/half;
                        roots[half+k] = {float(std::cos(phi)),float(std::sin(phi))};
                    }
                }
                for (int p=0; p<parts; ++p) {
                    auto* h = spectra.data()+p*n;
                    const int start = (2+p)*block;
                    for (int i=0; i<block && start+i<int(ir.size()); ++i)
                        h[i].r = ir[start+i]/float(n);
                    for (int half=block; half; half/=2)
                        for (int i=0; i<block; i+=16) tile<false>(h,half,i);
                }
            }
            void reset() noexcept { cursor = head = ready = dst = job = 0; }

            void compute() noexcept {
                const int previous = (head+parts)%(parts+1);
                auto* in = history.data() + previous*n;
                auto* mix = output.data() + dst*n;
                // A fixed number of jobs per 16 frames, independent of the
                // active processing block size. Ignore stale history on reset.
                const int active = std::min(ready,parts);
                const int budget = 2*(levels+active);
                for (int j=0; j<budget; ++j, ++job) {
                    const int index = job*16;
                    const int stage = index/block;
                    if (stage < levels) {
                        tile<false>(in,block>>stage,index&(block-1));
                    } else if (stage < levels+2*active) {
                        const int p = (stage-levels)/2;
                        const int offset = (index - levels*block)&(n-1);
                        const int source = (previous+parts+1-p)%(parts+1);
                        const auto* x = history.data()+source*n;
                        const auto* h = spectra.data()+p*n;
                        for (int i=offset; i<offset+16; ++i) {
                            const auto v = x[i]*h[i];
                            mix[i] = p ? mix[i]+v : v;
                        }
                    } else {
                        tile<true>(mix,1<<(stage-levels-2*active),index&(block-1));
                    }
                }
            }
            float step(float value) noexcept {
                auto* next = history.data() + head*n;
                next[cursor] = {value,0};
                next[cursor+block] = {};
                if (ready && (cursor&15)==15) compute();
                float result = 0;
                if (ready>=2) result = output[((dst+2)%3)*n+cursor].r;
                if (ready>=3) result += output[((dst+1)%3)*n+block+cursor].r;
                if (++cursor == block) {
                    cursor = job = 0;
                    ready = std::min(ready+1,parts+2);
                    head = (head+1)%(parts+1);
                    dst = (dst+1)%3;
                }
                return result;
            }
        };
        int taps = 0, index = 0;
        float direct[64]{}, samples[128]{};
        std::vector<Tier> tail;

        // Resample on prepare. Each source tap distributes its gain across a
        // windowed sinc, including normalization at the causal boundaries.
        void prepare(const float* ir, int count, int rate, float host) {
            const double ratio = double(host)/rate;
            const double width = std::max(1.,ratio);
            std::vector<float> h(std::size_t(std::ceil(count*ratio)),0.f);
            if (rate == host) {
                std::copy_n(ir,count,h.data());
            } else {
                for (int i=0; i<count; ++i) {
                    if (ir[i]==0) continue;
                    const double centre = i*ratio;
                    const int first = std::max(0,int(std::ceil(centre-16*width)));
                    const int last = std::min(int(h.size()),int(centre+16*width)+1);
                    const auto sinc = [&](int j) {
                        const double x = 3.141592653589793*(j-centre)/width;
                        return (x == 0. ? 1. : std::sin(x)/x)
                            * (.42+.5*std::cos(x/16)+.08*std::cos(x/8));
                    };
                    double sum = 0;
                    for (int j=first; j<last; ++j) sum += sinc(j);
                    if (std::abs(sum) < 1.e-6) {
                        h[std::min(int(h.size())-1,int(centre+0.5))] += ir[i];
                        continue;
                    }
                    const double scale = ir[i]/sum;
                    for (int j=first; j<last; ++j) h[j] += float(scale*sinc(j));
                }
            }
            taps = std::min(64,int(h.size()));
            std::copy_n(h.data(),taps,direct);
            tail.clear();
            for (int b=32; b*2<int(h.size()); b*=4) tail.emplace_back().prepare(h,b);
        }
        void reset() noexcept {
            index=0;
            std::fill_n(samples,128,0.f);
            for (auto& tier:tail) tier.reset();
        }
        float step(float x) noexcept {
            index = (index+63)&63;
            samples[index] = samples[index+64] = x;
            float result = 0;
            for (int j=0; j<taps; ++j) result += direct[j]*samples[index+j];
            for (auto& tier:tail) result += tier.step(x);
            return result;
        }
    };
