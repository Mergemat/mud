    // Each statement owns one note gate or controller. A new pitch
    // releases its previous key first. Keep room for pending note-offs
    // even if an audio-rate source floods the controller queue.
    struct MidiOutput {
        struct State { int channel=-1, key=0, value=0; bool note=false; };
        struct Event { int frame; unsigned char data[3]; };
        State slots[MUD_MIDI_SENDS]{};
        Event events[512+MUD_MIDI_SENDS]{};
        int count=0, cursor=0;
        unsigned dropped=0;
        void begin() noexcept { count=cursor=0; dropped=0; }
        void emit(int frame,int status,int key,int value) noexcept {
            events[count++]={cursor+frame,{static_cast<unsigned char>(status),
                                          static_cast<unsigned char>(key),
                                          static_cast<unsigned char>(value)}};
        }
        void release() noexcept {
            for (auto& slot:slots) {
                if (slot.note) emit(0,0x80+slot.channel,slot.key,0);
                slot={};
            }
        }
        void send(int frame,int index,bool note,float channel,float key,float value) noexcept {
            auto& state=slots[index];
            const int ch=int(std::clamp(channel,1.f,16.f)+.5f)-1;
            const int number=int(std::clamp(key,0.f,127.f)+.5f);
            const int level=int(std::clamp(value,0.f,1.f)*127.f+.5f);
            const bool same=ch==state.channel && number==state.key;
            if (note) {
                if (state.note && (!same || !level)) {
                    emit(frame,0x80+state.channel,state.key,0);
                    state={};
                }
                if (!level || state.note) return;
            } else if (same && level==state.value) return;
            if (count>=512) { ++dropped; return; }
            emit(frame,(note ? 0x90 : 0xb0)+ch,number,level);
            state={ch,number,level,note};
        }
    };
