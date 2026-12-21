// A voice belongs to a (channel, key) pair. Keep stolen notes in a
// newest-first linked list so releasing the pedal never scans the full
// MIDI key space for each voice. Zero is the list sentinel.
struct NoteBank {
    struct Voice { int id=0; float velocity=0; };
    struct Key {
        unsigned long long order=0;
        float strength=0, pressure=0;
        int next=0, prev=0;
        bool held=false;
    };
    struct Channel { float bend=0, pressure=0, slide=0; bool sustain=false; };
    Voice slots[MUD_VOICE_COUNT]{};
    Key keys[16*128+1]{};
    Channel channels[16]{};
    unsigned long long serial=0;
    int waiting=0;

    void reset() noexcept {
        for (auto& v:slots) v={};
        for (auto& k:keys) k={};
        for (auto& c:channels) c={};
        serial=waiting=0;
    }
    static int channel(int id) noexcept { return id ? (id-1)/128 : 0; }
    static int key(int id) noexcept { return id ? (id-1)%128 : 0; }
    void unlink(int id) noexcept {
        auto& k=keys[id];
        if (k.next) keys[k.next].prev=k.prev;
        if (k.prev) keys[k.prev].next=k.next;
        else if (waiting==id) waiting=k.next;
        k.prev=k.next=0;
    }
    void release(Voice& v) noexcept {
        v.velocity=0; // retain key and channel for the release tail
        if (!waiting) return;
        v={waiting, keys[waiting].strength};
        unlink(waiting);
    }
    void update(int ch,int number,float value) noexcept {
        auto& group=channels[ch];
        if (number==256) { group.bend=value; return; }
        if (number==257) { group.pressure=value; return; }
        if (number>=258) { keys[1+ch*128+number-258].pressure=value; return; }
        if (number==128+74) { group.slide=value; return; }
        if (number==128+64) group.sustain=value>=.5f;
        if (number==128+121) group={};
        const bool all=number==128+120 || number==128+123;
        if (all || number==128+121 || (number==128+64 && !group.sustain)) {
            // Remove pending notes before refilling any freed voices.
            for (int n=1+ch*128;n<=ch*128+128;++n) {
                if (all || !keys[n].held) { unlink(n); keys[n]={}; }
            }
            for (auto& v:slots)
                if (v.velocity>0 && !keys[v.id].order) release(v);
            return;
        }
        if (number>=128) return;
        const int id=1+ch*128+number;
        auto& k=keys[id];
        if (value==0) {
            k.held=false;
            if (group.sustain) return;
            unlink(id);
            k={};
            for (auto& v:slots) if (v.id==id && v.velocity>0) release(v);
            return;
        }
        unlink(id);
        auto* target=&slots[0];
        for (auto& v:slots) {
            if (v.id==id && v.velocity>0) { target=&v; break; }
            if (target->velocity>0 && (v.velocity==0 || keys[v.id].order<keys[target->id].order))
                target=&v;
        }
        if (target->velocity>0 && target->id!=id) {
            keys[target->id].next=waiting;
            if (waiting) keys[waiting].prev=target->id;
            waiting=target->id;
        }
        k.strength=value;
        k.held=true;
        k.pressure=0;
        k.order=++serial;
        *target={id,value};
    }
};
NoteBank notes{};
