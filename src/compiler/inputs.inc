public:
#ifdef MUD_SAMPLE_INPUT
    struct SampleStream {
        void* state=nullptr;
        const float* (*acquire)(void*,int,int,int&,int&) noexcept=nullptr;
        void (*release)(void*) noexcept=nullptr;
        const float* base[2]{};
        int stride=1;
    } stream;
    void setStream(SampleStream source,int frames,double hz) noexcept {
        stream=source;
        sampleFrames=frames;
        samplesPerMs=hz*.001;
        sampleDurationMs=float(frames/samplesPerMs);
    }
    // The caller retains immutable channel memory for the duration of process().
    void setSample(const float* l, const float* r, int frames, double hz) noexcept {
#ifdef MUD_FACTORY_SAMPLE
        if (!l) { l=factoryLeft; r=factoryRight; frames=factoryFrames; hz=factoryRate; }
#endif
        stream={};
        sampleData[0]=l;
        sampleData[1]=r ? r : l;
        sampleFrames=l && hz>0 && std::isfinite(hz) ? std::max(0,frames) : 0;
        samplesPerMs=sampleFrames ? hz*.001 : 1.;
        sampleDurationMs=float(sampleFrames/samplesPerMs);
    }
private:
#ifdef MUD_FACTORY_SAMPLE
    const float* sampleData[2] {factoryLeft,factoryRight};
    int sampleFrames=factoryFrames;
    double samplesPerMs=factoryRate*.001;
    float sampleDurationMs=float(factoryFrames/(factoryRate*.001));
#else
    const float* sampleData[2] {};
    int sampleFrames=0;
    double samplesPerMs=1.;
    float sampleDurationMs=0;
#endif
    // One head per expanded call and channel. A seek or wrap is not a
    // transposition. An explicit speed avoids estimation at grain starts.
    struct SampleHead {
        double last=-1, speed=1;
        float blend=1;
        // Address history must advance even if this voice is inaudible.
        void advance(double frame,double ratio=-1) noexcept {
            const double delta=std::abs(frame-last);
            speed=ratio>=0 ? ratio : (last<0 || delta>32 ? 1.0 : delta);
            last=frame;
        }
    };
    float interpolate(int c, SampleHead& head) noexcept {
        const double frame=head.last, step=head.speed;
        if (!(frame>=0 && frame<sampleFrames)) return 0;
        if (stream.state) {
            int begin=0, length=0;
            const auto* page=stream.acquire(stream.state,c,int(frame),begin,length);
            float full=0;
            if (page) {
                full=sincRead(page,length,frame-begin,step);
                stream.release(stream.state);
                if (!stream.base[c] || head.blend>=1) return full;
            } else {
                if (!stream.base[c]) { ++faults; return 0; }
                head.blend=0;
            }
            const int stride=stream.stride;
            const float low=sincRead(stream.base[c],1+(sampleFrames-1)/stride,
                                     frame/stride,step/stride);
            // Crossfade only the missing upper band over 5 ms. Each grain
            // and channel has its own ramp. Offline always uses full PCM.
            if (!page) return low;
            head.blend=std::min(1.f,head.blend+200.f/sampleRate);
            return low+(full-low)*head.blend;
        }
        const auto* data = sampleData[c];
        return sincRead(data,sampleFrames,frame,step);
    }
#endif
#ifdef MUD_FACTORY_BANK
private:
    static const SampleZone& zone(float key) noexcept {
        return zones[zoneForKey[int(std::clamp(key,0.f,127.f)+.5f)]];
    }
    float zoneAt(int c,float ms,float speed,float key) noexcept {
        const auto& z=zone(key);
        const double scale=z.rate*.001;
        return sincRead(z.data[c],z.frames,ms*scale,std::abs(double(speed))*z.rate/sampleRate);
    }
    float sampleVoice(int c,float key,float elapsed) noexcept {
        const auto& z=zone(key);
        const float speed=std::exp2((std::clamp(key,0.f,127.f)-z.root)/12.f);
        return zoneAt(c,elapsed*speed,speed,key);
    }
#endif
#if defined(MUD_SAMPLE_INPUT) || defined(MUD_FACTORY_BANK)
    float sincRead(const float* data,int sampleFrames,double frame,double step) noexcept {
        if (!(frame>=0 && frame<sampleFrames)) return 0;
        const int centre = int(frame);
        if (step<=1 && frame==centre) return clean(data[centre]);
        // Blackman-windowed sinc. Widen the kernel on downsampling. Bound
        // CPU even for extreme modulation, without reading beyond the clip.
        const double scale = 128.0 * std::clamp(1.0/ std::max(1.,step*1.15-0.15), 0.0, 1.0);
        const int radius = int(std::min(192.,std::ceil(2048./scale)));
        const int first = std::max(0,centre-radius+1);
        const int last = centre + std::min(sampleFrames-1-centre,radius);
        double sum=0, gain=0;
        for (int i=first;i<=last;++i) {
            const double u = std::abs(i-frame)*scale;
            if (u>=2048.) continue;
            const int k=int(u);
            const double w=sincTable[k]+(u-k)*(sincTable[k+1]-sincTable[k]);
            sum+=w*data[i];
            gain+=w;
        }
        return gain>1e-9 ? clean(float(sum/gain)) : 0.f;
    }
public:
#endif
#ifdef MUD_AUX_INPUT
    const float* side[2*MUD_AUX_INPUT] {};
    void advanceSidechain(int frames) noexcept {
        for (auto& ptr : side) if (ptr) ptr += frames;
    }
    void setSidechain(const float* l, const float* r, int bus = 0) noexcept {
        if (bus < 0 || bus >= MUD_AUX_INPUT) return;
        side[2*bus] = l;
        side[2*bus+1] = r ? r : l;
    }
    float aux(int c, int frame, int bus = 0) noexcept {
        const auto* data = side[2*bus+c];
        return data ? clean(data[frame]) : 0.f;
    }
#endif
#ifdef MUD_MIDI_INPUT
    // Packed address = zero-based channel * 512 + note (0..127),
    // CC (128..255), bend (256), channel pressure (257) or poly pressure.
    struct MidiState {
        float merged[256]{}, held[16][128]{};
        void merge(int key) noexcept {
            float v=0;
            for (auto& channel:held) v=std::max(v,channel[key]);
            merged[key]=v;
        }
        void update(int ch,int number,float value) noexcept {
            if (number>=256) return;
            if (number<128) {
                held[ch][number]=value;
                merge(number);
                return;
            }
            if (number==248 || number==251) {
                for (int n=0;n<128;++n) if (held[ch][n]>0) { held[ch][n]=0; merge(n); }
            }
            merged[number]=value;
        }
    };
    MidiState midi{};
    float noteLevel(int key) const noexcept { return midi.merged[key]; }
    void setMidi(int index, float value) noexcept {
        if (index < 0 || index >= 16*512 || !std::isfinite(value)) return;
        const int ch=index/512, number=index%512;
        if (number>=386) return;
        value=std::clamp(value,number==256 ? -1.f : 0.f,1.f);
#ifdef MUD_VOICE_COUNT
        notes.update(ch,number,value);
#endif
        midi.update(ch,number,value);
    }
#endif
private:
