    // Causal normalized correlation on a decimated stream. Advancing all
    // lags by one sample spreads work across callbacks, even for low voices.
    struct PitchTracker {
        static constexpr int mask=511, capacity=256;
        float ring[mask+1]{}, score[capacity]{};
        // Two sums per lag. Rebuild the sliding total every window so the
        // error after a loud section cannot accumulate into later silence.
        struct Totals {
            double xy=0, energy=0, newXY=0, newEnergy=0;
        } sums[capacity]{};
        int ptr=0, skip=0, decimate=1, length=1, count=0, since=0, hop=1, limit=0;
        float rate=0, highpass=0, lowpass=0, dc=0, poles[4]{};
        float hz=0, confidence=0;
        void reset(float sr) noexcept {
            *this={};
            decimate=std::max(1,int(sr/12000.f+0.5f));
            rate=sr/decimate;
            highpass=1-std::exp(-220.f/sr);
            lowpass=1-std::exp(-15080.f/sr);
            length=std::clamp(int(rate*.012f),16,208);
            limit=std::min(capacity-2,int(rate/65.f)+3);
            hop=std::max(1,int(rate*.0015f));
        }
        // Refine the best lag only. Minimise the error against an 8-point
        // fractional delay, avoiding the bias of a parabola on upper notes.
        float refine(float period) const noexcept {
            const int base=int(period);
            if (base<4 || base+length+6>mask) return period;
            double weights[8]{};
            for(int j=-3;j<=4;++j) {
                double w=1;
                for(int k=-3;k<=4;++k) if(k!=j) w*=(double(period)-base-k)/(j-k);
                weights[j+3]=w;
            }
            double slope=0, power=0;
            for(int i=2;i<length;++i) {
                double delayed=0;
                for(int j=-3;j<=4;++j)
                    delayed+=weights[j+3]*ring[(ptr-i-base-j)&mask];
                double gradient=.5*(ring[(ptr-i-1)&mask]-ring[(ptr-i+1)&mask]);
                power+=gradient*gradient;
                slope+=gradient*(ring[(ptr-i)&mask]-delayed);
            }
            return period+float(std::clamp(slope/(power+1e-20),-.1,.1));
        }
        void detect(float lo,float hi) noexcept {
            const int low=std::max(2,int(rate/1500.f)-1);
            const int high=std::min(limit-1,int(rate/65.f)+1);
            for(int k=low-1;k<=high+1;++k) {
                const auto& t=sums[k];
                score[k]=t.energy>length*1.e-9 ? float(2*t.xy/t.energy) : 0.f;
            }
            // A later lag has to explain substantially more of the signal
            // to beat the fundamental. Keep continuity through weak partials.
            float best=0, period=0, peak=0;
            for(int k=low;k<=high;++k) {
                float a=score[k-1], b=score[k], d=score[k+1];
                if (b<.33f || b<=a || b<d) continue;
                float x=.5f*(d-a)/(2*b-a-d);
                float lag=k+x;

                float quality=std::min(1.f,b+.25f*x*(d-a));
                float distance=std::abs(lag*hz/rate-1);
                float merit=quality+.055f*std::max(0.f,1-distance*9);
                if (merit>best+.072f) {
                    best=merit; period=lag; peak=quality;
                }
            }
            confidence=0;
            if (period>0) {
                if (peak>.9f) period=refine(period);
                const float candidate=rate/period;
                if(candidate>=lo*.999f && candidate<=hi*1.001f) {
                    hz=candidate;
                    confidence=peak;
                }
            }
        }
        float push(float sample,float lo,float hi) noexcept {
            dc+=highpass*(sample-dc);
            float x=sample-dc;
            for (auto& y:poles) { y+=lowpass*(x-y); x=y; }
            if (++skip<decimate) return hz;
            skip=0;
            const auto old=ring[(ptr-length)&mask];
            ring[ptr]=x;
            for (int k=1;k<=limit;++k) {
                const double y=ring[(ptr-k)&mask], past=ring[(ptr-length-k)&mask];
                const double xy=x*y, energy=double(x)*x+y*y;
                auto& t=sums[k];
                t.xy+=xy-old*past;
                t.energy+=energy-(double(old)*old+past*past);
                t.newXY+=xy; t.newEnergy+=energy;
            }
            if (++count==length) {
                count=0;
                for (int k=1;k<=limit;++k) {
                    auto& t=sums[k];
                    t.xy=t.newXY; t.energy=t.newEnergy; t.newXY=t.newEnergy=0;
                }
            }
            ptr=(ptr+1)&mask;
            if (++since>=hop) {
                since=0;
                detect(std::clamp(lo,65.f,1500.f),std::clamp(hi,65.f,1500.f));
            }
            return hz;
        }
    } tracker[2];
