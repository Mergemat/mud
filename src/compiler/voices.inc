// Stable voice slots, updated only at event boundaries. A released voice
// keeps its pitch for the envelope tail. Stolen keys can resume when a
// newer key is released. All storage is fixed before the first callback.
struct NoteBank {
    struct Voice { int key=0; float velocity=0; };
    Voice slots[MUD_VOICE_COUNT]{};
    unsigned long long order[128]{}, serial=0;
    float strength[128]{};

    void update(int number,float value,const float* midi) noexcept {
        if (number==248 || number==251) {
            *this={};
            return;
        }
        if (number==192) {
            if (value < .5f) {
                for (int n=0;n<128;++n) if (midi[n]==0) order[n]=0;
                for (auto& v:slots) if (!order[v.key]) release(v);
            }
            return;
        }
        if (number>=128) return;
        if (value==0) {
            if (midi[192]>=.5f) return;
            order[number]=0;
            for (auto& v:slots) if (v.key==number && v.velocity!=0) release(v);
            return;
        }
        auto* target=&slots[0];
        for (auto& v:slots) {
            if (v.key==number && v.velocity!=0) {target=&v;break;}
            if (target->velocity!=0 && (v.velocity==0 || order[v.key]<order[target->key])) target=&v;
        }
        strength[number]=value;
        order[number]=++serial;
        *target={number,value};
    }
    void release(Voice& v) noexcept {
        v.velocity=0;
        int next=-1;
        for (int n=0;n<128;++n) {
            if (!order[n] || (next>=0 && order[n]<=order[next])) continue;
            bool held=false;
            for (const auto& voice:slots) held |= voice.velocity>0 && voice.key==n;
            if (!held) next=n;
        }
        if (next>=0) v={next,strength[next]};
    }
};
NoteBank notes{};
