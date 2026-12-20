    std::uint64_t faults = 0;
private:
    // A permanent host delay keeps bypass, parallel tracks and the scope in
    // sync. Split the padding around DSP so state sees aligned input too.
    static constexpr int chunk = 128;
    struct Path {
        Voice dsp;
        int before = 0, after = 0;
        float pending[4][64] {};
        unsigned cursor = 0;

        void start(double rate, Quality target) noexcept {
            dsp.start(rate, target);
            const int factor = dsp.factor;
            const int delay = factor == 1 ? 0 : 80 - 32 / factor;
            before = (firDelay - delay) / 2;
            after = firDelay - delay - before;
            std::memset(pending, 0, sizeof(pending));
            cursor = 0;
        }

        void process(float* l, float* r, int n, const float* params, float* a, float* b, int tap) noexcept {
            dsp.process(l, r, n, params, a, b, tap);
            if (!after) return;
            float* channels[] = {l, r, a, b};
            for (int c = 0; c < 4; ++c) {
                if (!channels[c]) continue;
                for (int j = 0; j < n; ++j) {
                    const unsigned k = cursor + j;
                    const auto value = channels[c][j];
                    channels[c][j] = pending[c][(k-after) & 63];
                    pending[c][k & 63] = value;
                }
            }
            cursor += n;
        }
    } paths[2];
    double rate = 0;
    unsigned cursor = 0;
#ifdef MUD_AUX_INPUT
    const float* side[2] {};
    float sideHistory[2][128] {};
#endif
#ifdef MUD_MIDI_INPUT
    float midi[256] {};
#ifdef MUD_VOICE_COUNT
    Voice::NoteBank notes{};
#endif
#endif
    float history[2][128] {};
    int active = -1, progress = -1, fade = 0, lastTap = -1;

    void processPath(Path& path, float* l, float* r, int n, const float* params,
                     float* a, float* b, int tap) noexcept {
        path.process(l, r, n, params, a, b, tap);
        faults += path.dsp.faults;
        path.dsp.faults = 0;
    }

public:
#ifdef MUD_SAMPLE_INPUT
    void setSample(const float* l,const float* r,int frames,double hz) noexcept {
        for(auto& path:paths)path.dsp.setSample(l,r,frames,hz);
    }
#endif
#ifdef MUD_AUX_INPUT
    void advanceSidechain(int frames) noexcept {
        for (auto& ptr : side) if (ptr) ptr += frames;
    }
    void setSidechain(const float* l, const float* r) noexcept {
        side[0] = l; side[1] = r ? r : l;
    }
#endif
#ifdef MUD_MIDI_INPUT
    void setMidi(int index, float value) noexcept {
        if (index < 0 || index >= 256 || !std::isfinite(value)) return;
        midi[index] = std::clamp(value,0.f,1.f);
#ifdef MUD_VOICE_COUNT
        notes.update(index,midi[index],midi);
#endif
        if (index==248 || index==251) std::fill_n(midi,128,0.f);
        for (auto& p : paths) p.dsp.setMidi(index, value);
    }
#endif
    void setTempo(double bpm, bool valid) noexcept {
        for (auto& p : paths) p.dsp.setTempo(bpm, valid);
    }
    void prepare(double hz) {
        rate = std::isfinite(hz) && hz >= 1 && hz <= 768000 ? hz : 48000;
        for (auto& path : paths) path.dsp.allocate();
        fade = std::max(64, int(rate * 0.005 + 0.5));
        reset();
    }
    void reset() noexcept {
        faults = cursor = 0;
        active = progress = lastTap = -1;
        std::memset(history, 0, sizeof(history));
#ifdef MUD_AUX_INPUT
        std::memset(sideHistory, 0, sizeof(sideHistory));
        setSidechain(nullptr, nullptr);
#endif
#ifdef MUD_MIDI_INPUT
        std::memset(midi, 0, sizeof(midi));
#ifdef MUD_VOICE_COUNT
        notes={};
#endif
#endif
    }

    void process(float* l, float* r, int frames, const float* params,
                 float* a = nullptr, float* b = nullptr, int tap = -1) noexcept {
        if (!rate || !l || frames <= 0) return;
        if (!r) b = nullptr;
        if (tap < 0 || tap >= tapCount || (!a && !b)) { a = b = nullptr; tap = -1; }
        if (lastTap != tap) {
            for (auto& p : paths) {
                std::memset(p.pending[2], 0, sizeof(p.pending[2]));
                std::memset(p.pending[3], 0, sizeof(p.pending[3]));
            }
            lastTap = tap;
        }
        const auto target = requested(params);
        if (active < 0) {
            active = 0;
            paths[0].start(rate, target);
#ifdef MUD_MIDI_INPUT
            std::memcpy(paths[0].dsp.midi, midi, sizeof(midi));
#ifdef MUD_VOICE_COUNT
            paths[0].dsp.notes=notes;
#endif
#endif
        }
#ifdef MUD_AUX_INPUT
        int offset = 0;
#endif
        while (frames > 0) {
            auto& current = paths[active];
            auto& next = paths[1-active];
            // Coalesce rapid edits. A new request never truncates a fade
            // or requires a third live processor.
            if (progress < 0 && target != current.dsp.mode) {
                next.start(rate, target);
                next.dsp.resume(current.dsp);
#ifdef MUD_AUX_INPUT
                for (int c = 0; c < 2; ++c)
                    next.dsp.prime(c+2, sideHistory[c], cursor-next.before);
#endif
#ifdef MUD_MIDI_INPUT
                std::memcpy(next.dsp.midi, midi, sizeof(midi));
#ifdef MUD_VOICE_COUNT
            next.dsp.notes=notes;
#endif
#endif
                for (int c = 0; c < (r ? 2 : 1); ++c)
                    next.dsp.prime(c, history[c], cursor - next.before);
                progress = 0;
            }
            const int end = latencySamples + fade;
            int n = std::min(frames, chunk);
            if (progress >= 0) n = std::min(n, end-progress);
            float incoming[4][chunk];
            float* outputs[] = {l, r, a, b};
            for (int c = 0; c < (r ? 2 : 1); ++c) {
                auto* x = outputs[c];
                auto* ring = history[c];
                for (int i = 0; i < n; ++i) {
                    const unsigned k = cursor + i;
                    ring[k & 127] = x[i];
                    x[i] = ring[(k-current.before) & 127];
                    if (progress >= 0) incoming[c][i] = ring[(k-next.before) & 127];
                }
            }
#ifdef MUD_AUX_INPUT
            float first[2][chunk], second[2][chunk];
            for (int c = 0; c < 2; ++c) {
                auto* ring = sideHistory[c];
                for (int i = 0; i < n; ++i) {
                    const unsigned k = cursor + i;
                    ring[k & 127] = side[c] ? side[c][offset+i] : 0.f;
                    first[c][i] = ring[(k-current.before) & 127];
                    if (progress >= 0) second[c][i] = ring[(k-next.before) & 127];
                }
            }
            current.dsp.setSidechain(first[0], first[1]);
            if (progress >= 0) next.dsp.setSidechain(second[0], second[1]);
            offset += n;
#endif
            cursor += n;
            processPath(current, l, r, n, params, a, b, tap);
            if (progress >= 0) {
                processPath(next, incoming[0], r ? incoming[1] : nullptr, n, params,
                            a ? incoming[2] : nullptr, b ? incoming[3] : nullptr, tap);
                // Let the output FIR fill before a complementary smoothstep.
                for (int i = 0; i < n; ++i) {
                    if (++progress <= latencySamples) continue;
                    const float u = float(progress-latencySamples) / fade;
                    const float mix = u*u*(3.0f-2.0f*u);
                    for (int c = 0; c < 4; ++c)
                        if (outputs[c]) outputs[c][i] = (1-mix)*outputs[c][i] + mix*incoming[c][i];
                }
                if (progress == end) { active = 1-active; progress = -1; }
            }
            l += n;
            if (r) r += n;
            if (a) a += n;
            if (b) b += n;
            frames -= n;
        }
    }
};
