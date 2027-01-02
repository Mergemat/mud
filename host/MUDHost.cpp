// Only this host adapter depends on JUCE. The kernel and compiler are host-neutral.
#include <juce_audio_processors/juce_audio_processors.h>
#if JUCE_MAC
 #include <objc/message.h>
 #include <objc/runtime.h>
#endif
#include <array>
#include <atomic>
#include <cmath>
#include <cstring>
#include <vector>
#include "plugin.hpp"
#include "Automation.hpp"
#ifdef MUD_HAS_SAMPLE
 #include "SampleSlot.hpp"
#endif
 #include "NativeAnalysis.hpp"
 #include "Observations.hpp"

namespace mud::host {
using namespace juce;
constexpr auto parameterCount = parameters.size();
using Values = std::array<float, parameterCount>;

// JUCE AUv2 invokes Reset synchronously on entering bypass. The host must
// still be able to clear the pipeline with an explicit AudioUnitReset. Use
// the wrapper's private property callback to identify just its own reset.
// This control is intentionally absent from the public effect parameters.
class AUBypass final : public AudioParameterBool {
public:
    AUBypass() : AudioParameterBool(ParameterID("mud.au.bypass", 1), "Bypass", false) {}

    bool consumeEntryReset() noexcept { return pending.exchange(false); }
    void restore(bool active) {
        // State recall does not issue the property setter's implicit reset.
        static_cast<AudioProcessorParameter&>(*this).setValue(active ? 1.0f : 0.0f);
        pending.store(false);
    }
private:
    void valueChanged(bool active) override { pending.store(active); }
    static_assert(std::atomic<bool>::is_always_lock_free);
    std::atomic<bool> pending { false };
};

class NumericParameter final : public AudioParameterFloat {
public:
    using AudioParameterFloat::AudioParameterFloat;
    bool isDiscrete() const override { return range.interval > 0; }
    int getNumSteps() const override {
        return isDiscrete() ? int(std::round((range.end-range.start)/range.interval))+1
                            : AudioProcessor::getDefaultNumParameterSteps();
    }
};

static NormalisableRange<float> mapping(const Parameter& p) {
    if (!p.logarithmic) return {p.minimum,p.maximum,p.step};
    return {p.minimum,p.maximum,
        [](float lo,float hi,float t) {
            if (t<=0 || t>=1) return t<=0 ? lo : hi;
            return float(lo*std::exp(t*std::log(double(hi)/lo)));
        },
        [](float lo,float hi,float v) { return float(std::log(double(v)/lo)/std::log(double(hi)/lo)); }};
}

class Processor final : public AudioProcessor {
public:
    static BusesProperties routing() {
        BusesProperties buses;
#ifndef MUD_OUTPUT_ONLY
        buses = buses.withInput("Input", AudioChannelSet::stereo(), true);
#endif
#ifdef MUD_SIDECHAIN
        for (int i=1; i<=MUD_SIDECHAIN; ++i) {
            auto name = i==1 ? String("Sidechain") : String("Sidechain ") + String(i);
            buses = buses.withInput(name, AudioChannelSet::stereo(), false);
        }
#endif
        buses = buses.withOutput("Output", AudioChannelSet::stereo(), true);
#ifdef MUD_STEMS
        for (auto* name : stemNames)
            buses = buses.withOutput(String(name), AudioChannelSet::stereo(), false);
#endif
        return buses;
    }
    Processor() : AudioProcessor(routing()) {
        setLatencySamples(Kernel::latencySamples);
        if constexpr (Kernel::maxLatencySamples > 0)
            if (wrapperType == wrapperType_AudioUnit) auBypass = std::make_unique<AUBypass>();
        for (size_t i = 0; i < parameterCount; ++i) {
            const auto& p = parameters[i];
            if (p.count) {
                StringArray labels;
                for (int j = 0; j < p.count; ++j) labels.add(p.choices[j].label);
                controls[i] = new AudioParameterChoice(ParameterID(p.id, p.version), p.label, labels, p.index(p.initial));
            } else {
                const auto unit = String(p.unit) == "Float" ? String() : String(p.unit);
                controls[i] = new NumericParameter(ParameterID(p.id, p.version), p.label,
                    mapping(p), p.initial,
                    AudioParameterFloatAttributes().withLabel(unit));
            }
            addParameter(controls[i]); // Transfers ownership to AudioProcessor.
        }
    }

    const String getName() const override { return JucePlugin_Name; }
#ifdef MUD_MIDI
    // Read-only mirror for editor keys. No callbacks into UI code from DSP.
    std::array<std::atomic<unsigned char>,128> noteVelocity{};
    std::atomic<unsigned> noteRevision{};
    void clearNotes() noexcept {
        for (auto& v:noteVelocity) v.store(0,std::memory_order_relaxed);
        noteRevision.fetch_add(1,std::memory_order_release);
    }
#endif
    bool acceptsMidi() const override { return JucePlugin_WantsMidiInput != 0; }
#ifdef MUD_MPE
    bool supportsMPE() const override { return true; }
#endif
#if JucePlugin_ProducesMidiOutput
    Kernel::MidiOutput outgoing;
    bool releaseKeys=false;
#endif
    bool producesMidi() const override { return JucePlugin_ProducesMidiOutput!=0; }
    bool isMidiEffect() const override { return false; }
    double getTailLengthSeconds() const override { return tailSeconds; }
    int getNumPrograms() override { return int(std::size(programs)); }
    int getCurrentProgram() override { return std::max(0,selected.load()); }
    void setCurrentProgram(int index) override {
        if (index < 0 || index >= getNumPrograms()) return;
        const Batch transaction(*this);
        for (size_t i=0; i<parameterCount; ++i) set(i,programs[index].values[i]);
        selected.store(index);
        ++presetRevision;
    }
    const String getProgramName(int index) override {
        return index>=0 && index<getNumPrograms() ? String(programs[index].name) : String{};
    }
    std::atomic<unsigned> presetRevision{};
    String presetLabel() {
        const auto index = selected.load();
        if (index < 0) { const ScopedLock lock(sessionLock); return customName; }
        for (size_t i=0; i<parameterCount; ++i)
            if (std::abs(read(i) - programs[index].values[i]) > 1.e-6f * (parameters[i].maximum-parameters[i].minimum))
                return getProgramName(index) + " *";
        return getProgramName(index);
    }
    void userPreset(const String& name) {
        const ScopedLock lock(sessionLock);
        customName = name;
        selected.store(-1);
        ++presetRevision;
    }
#ifdef MUD_HAS_SAMPLE
    SampleSlot samples;
#endif
#ifdef MUD_SHADER
    // Stable layer order in the embedded scene. No GPU work at audio startup.
    std::vector<std::shared_ptr<struct ShaderProgram>> shaderPrograms;
#endif
    void changeProgramName(int, const String&) override {}
    bool hasEditor() const override { return true; }
    AudioProcessorEditor* createEditor() override;
    AudioProcessorParameter* getBypassParameter() const override { return auBypass.get(); }

    bool isBusesLayoutSupported(const BusesLayout& layout) const override {
#ifdef MUD_SIDECHAIN
        if (layout.inputBuses.size() != MUD_SIDECHAIN+1) return false;
        for (int i=1; i<=MUD_SIDECHAIN; ++i) {
            const auto& bus = layout.inputBuses.getReference(i);
            if (!bus.isDisabled() && bus!=AudioChannelSet::mono() && bus!=AudioChannelSet::stereo()) return false;
        }
#endif
        const auto& main = layout.getMainOutputChannelSet();
#ifdef MUD_STEMS
        if (layout.outputBuses.size() != MUD_STEMS+1) return false;
        for (int i=1; i<=MUD_STEMS; ++i) {
            const auto& bus = layout.outputBuses.getReference(i);
            if (!bus.isDisabled() && bus!=main) return false;
        }
#endif
        return (main == AudioChannelSet::mono() || main == AudioChannelSet::stereo()
#ifdef MUD_SURROUND
            || main == AudioChannelSet::quadraphonic() || main == AudioChannelSet::create5point1()
            || main == AudioChannelSet::create7point1() || main == AudioChannelSet::create7point1point4()
#endif
        )
#ifdef MUD_OUTPUT_ONLY
            && layout.inputBuses.isEmpty();
#else
            && main == layout.getMainInputChannelSet();
#endif
    }

    void prepareToPlay(double rate, int) override {
#ifdef MUD_MIDI
        clearNotes();
#endif
#if JucePlugin_ProducesMidiOutput
        releaseKeys=true;
#endif
        prepared = false;
        // A property set before initialization has no paired wrapper reset.
        if (auBypass) auBypass->consumeEntryReset();
        if (!std::isfinite(rate) || rate < 1 || rate > 768000) return;
        try {
            mainPair.prepare(rate);
#ifdef MUD_SURROUND
            // Prepare independent DSP and bypass history for each additional
            // pair. No surround allocation or processing on mono/stereo tracks.
            surround.clear();
            for (int ch=2; ch<getMainBusNumOutputChannels(); ch+=2) {
                auto pair = std::make_unique<Pair>();
                pair->prepare(rate);
                surround.push_back(std::move(pair));
            }
#endif
        } catch (const std::bad_alloc&) {
            // Keep the bus in pass-through if the requested delay memory cannot
            // be prepared. Never propagate an allocation exception into a DAW.
            return;
        }
        activeLatency = kernel.latencyAt(rate);
        setLatencySamples(activeLatency);
        hostBpm.store(0.f, std::memory_order_relaxed);
        for (size_t i = 0; i < parameterCount; ++i) committed[i] = read(i);
        spectrum.prepare(rate, activeLatency);
        prepared = true;
    }

    void reset() override {
#ifdef MUD_MIDI
        clearNotes();
#endif
        if (auBypass && auBypass->consumeEntryReset()) return;
#if JucePlugin_ProducesMidiOutput
        releaseKeys=true;
#endif
        if (prepared) {
            mainPair.reset();
#ifdef MUD_SURROUND
            for (auto& pair : surround) pair->reset();
#endif
        }
        spectrum.reset();
    }
    void releaseResources() override {
#ifdef MUD_MIDI
        clearNotes();
#endif
        prepared = false;
        spectrum.reset();
    }

    void processBlock(AudioBuffer<float>& buffer, MidiBuffer& midi) override {
        dispatch(buffer, midi, auBypass && auBypass->get());
    }
    void processBlockBypassed(AudioBuffer<float>& buffer, MidiBuffer& midi) override {
        dispatch(buffer, midi, true);
    }

    // Store physical values by stable ID. Reordering declarations preserves state.
    void getStateInformation(MemoryBlock& dest) override {
        XmlElement state("MUDState");
        state.setAttribute("version", 2);
        if (auBypass) state.setAttribute("auBypass", auBypass->get());
        state.setAttribute("product", static_cast<int>(JucePlugin_PluginCode));
        for (size_t i = 0; i < parameterCount; ++i) {
            auto* entry = state.createNewChildElement("Value");
            entry->setAttribute("id", parameters[i].id);
            entry->setAttribute("v", static_cast<double>(read(i)));
        }
        state.setAttribute("program",selected.load());
        if (selected.load()<0) state.setAttribute("userPreset",presetLabel());
#ifdef MUD_HAS_SAMPLE
        state.setAttribute("sample",samples.reference());
#endif
        const auto saved = session();
        if (saved != "{}") state.setAttribute("session", saved);
        copyXmlToBinary(state, dest);
    }

    // DAW state references the original path. Exported presets instead
    // collect their media beside the preset so the folder can travel.
    static bool savePreset(const File& file, const MemoryBlock& snapshot) {
        auto state=getXmlFromBinary(snapshot.getData(),int(snapshot.getSize()));
        if (!state) return false;
        File collected;
#ifdef MUD_HAS_SAMPLE
        const auto path=state->getStringAttribute("sample");
        state->removeAttribute("sample");
        if (path.isNotEmpty()) {
            if (!File::isAbsolutePath(path)) return false;
            const File original(path);
            if (!original.existsAsFile()) return false;
            const auto folder=file.getParentDirectory();
            auto asset=folder.getChildFile(original.getFileName());
            if (asset.isSymbolicLink() || (asset!=original && !asset.hasIdenticalContentTo(original)))
                asset=folder.getNonexistentChildFile(original.getFileNameWithoutExtension(),original.getFileExtension());
            if (!asset.existsAsFile()) {
                if (!original.copyFileTo(asset)) return false;
                collected=asset;
            }
            state->setAttribute("sampleFile",asset.getFileName());
        }
#endif
        MemoryBlock encoded;
        copyXmlToBinary(*state,encoded);
        if (file.replaceWithData(encoded.getData(),encoded.getSize())) return true;
        if (collected!=File{}) collected.deleteFile();
        return false;
    }
    bool openPreset(const File& file) {
        MemoryBlock data;
        if (file.getSize()<=0 || file.getSize()>16*1024*1024 || !file.loadFileAsData(data)) return false;
        return recall(data.getData(),int(data.getSize()),&file);
    }
    void setStateInformation(const void* data, int size) override {
        recall(data,size,nullptr);
    }
    bool recall(const void* data, int size, const File* preset) {
        if (data == nullptr || size <= 0 || size > 16 * 1024 * 1024) return false;
        const auto state = getXmlFromBinary(data, size);
        if (!state || !state->hasTagName("MUDState") || state->getIntAttribute("version") < 1
            || state->getIntAttribute("version") > 2
            || state->getIntAttribute("product") != static_cast<int>(JucePlugin_PluginCode)) return false;
#ifdef MUD_HAS_SAMPLE
        auto path=state->getStringAttribute("sample");
        if (state->hasAttribute("sampleFile")) {
            const auto name=state->getStringAttribute("sampleFile");
            if (!preset || name.isEmpty() || name=="." || name==".." || name.containsAnyOf("/\\:")) return false;
            const auto asset=preset->getSiblingFile(name);
            if (asset.isSymbolicLink() || !asset.hasFileExtension("wav;aif;aiff")) return false;
            path=asset.getFullPathName();
        } else if (preset && path.isNotEmpty() && state->getIntAttribute("version")>=2) return false;
        samples.restore(path);
#else
        ignoreUnused(preset);
#endif
        const Batch transaction(*this);
        const int index = state->getIntAttribute("program");
        if (index<0) userPreset(state->getStringAttribute("userPreset","User"));
        else { selected.store(index < getNumPrograms() ? index : 0); ++presetRevision; }
        if (auBypass && state->hasAttribute("auBypass"))
            auBypass->restore(state->getBoolAttribute("auBypass"));
        // A control introduced after this snapshot must start from its
        // declared default, independently of the previously loaded sound.
        Values restored{};
        for (size_t i=0;i<parameterCount;++i) restored[i]=parameters[i].initial;
        for (const auto* entry : state->getChildWithTagNameIterator("Value")) {
            const auto id = entry->getStringAttribute("id");
            for (size_t i = 0; i < parameterCount; ++i) {
                if (id == parameters[i].id) {
                    const auto value=entry->getDoubleAttribute("v",parameters[i].initial);
                    if (std::isfinite(value)) restored[i]=float(std::clamp(value,double(parameters[i].minimum),double(parameters[i].maximum)));
                    break;
                }
            }
        }
        for (size_t i=0;i<parameterCount;++i) set(i,restored[i]);
        saveSession(state->getStringAttribute("session", "{}"), true);
        return true;
    }

    // Session JSON is only touched by editor and state serialization calls.
    String session() const {
        const ScopedLock lock(sessionLock);
        return sessionData;
    }
    void saveSession(const String& text, bool restored = false) {
        const bool valid = text.getNumBytesAsUTF8() <= 65536 && JSON::parse(text).isObject();
        if (!valid && !restored) return;
        {
            const ScopedLock lock(sessionLock);
            sessionData = valid ? text : String("{}");
            if (restored) ++restores;
        }
        if (!restored) updateHostDisplay(ChangeDetails{}.withNonParameterStateChanged(true));
    }
    std::atomic<unsigned> restores { 0 };

    // A block racing an editor batch keeps the last complete set. Never
    // spin or lock the audio thread waiting for JUCE gesture callbacks.
    struct Batch {
        Processor& p;
        explicit Batch(Processor& owner) : p(owner) { ++p.writers; }
        ~Batch() { ++p.revision; --p.writers; }
    };

    float read(size_t i) const noexcept {
        const auto& p = parameters[i];
        if (p.count) return p.choices[static_cast<AudioParameterChoice*>(controls[i])->getIndex()].value;
        const auto v = static_cast<AudioParameterFloat*>(controls[i])->get();
        return std::isfinite(v) ? std::clamp(v, p.minimum, p.maximum) : p.initial;
    }

    void set(size_t i, double value) {
        if (!std::isfinite(value)) return;
        const auto& p = parameters[i];
        const auto bounded = std::clamp(static_cast<float>(value), p.minimum, p.maximum);
        auto& c = *controls[i];
        const auto normalized = c.convertTo0to1(p.count ? float(p.index(bounded)) : bounded);
        if (c.getValue() != normalized) c.setValueNotifyingHost(normalized);
    }

    // A single atomic carries both tempo and validity to the UI. Zero denotes
    // missing tempo, so the editor can use exactly the DSP fallback.
    static_assert(std::atomic<float>::is_always_lock_free);
    std::atomic<float> hostBpm { 0.0f };
    Automation<parameterCount> automation;
    Observations observations;
    SpectrumQueue spectrum;
    std::array<RangedAudioParameter*, parameterCount> controls {};
private:
    std::atomic<int> selected{};
    String customName;
    mutable CriticalSection sessionLock;
    String sessionData { "{}" };
    std::atomic<unsigned> writers { 0 }, revision { 0 };
    Values committed {};
    void dispatch(AudioBuffer<float>& buffer, [[maybe_unused]] MidiBuffer& midi, bool bypassed) noexcept {
#ifdef MUD_OUTPUT_ONLY
        buffer.clear();
#endif
#ifdef MUD_HAS_SAMPLE
        SampleSlot::Block clip(samples,kernel,isNonRealtime());
#endif
        // Capture the playhead once. MIDI and automation splits must not
        // restart the song clock at the beginning of the host block.
        double bpm = 0.0;
        Kernel::Transport time;
        time.playing = time.valid = false;
        if (auto* playHead = getPlayHead()) {
            if (auto pos = playHead->getPosition()) {
                bpm = pos->getBpm().orFallback(0.0);
                time.playing = pos->getIsPlaying();
                if (auto ppq = pos->getPpqPosition(); ppq && std::isfinite(*ppq)) {
                    time.ppq = *ppq;
                    time.valid = true;
                }
                if (auto bar = pos->getPpqPositionOfLastBarStart(); bar && std::isfinite(*bar))
                    time.bar = *bar;
                if (auto meter = pos->getTimeSignature(); meter && meter->numerator>0 && meter->denominator>0) {
                    time.top = meter->numerator;
                    time.bottom = meter->denominator;
                }
                if (auto loop = pos->getLoopPoints(); loop && std::isfinite(loop->ppqStart) &&
                    std::isfinite(loop->ppqEnd) && loop->ppqEnd>loop->ppqStart) {
                    time.start = loop->ppqStart;
                    time.end = loop->ppqEnd;
                    time.looping = pos->getIsLooping();
                }
            }
        }
        const bool hasTempo = bpm >= 1.0 && bpm <= 1000.0;
        kernel.setTempo(bpm, hasTempo);
        kernel.setTransport(time);
#ifdef MUD_SURROUND
        for (auto& pair : surround) {
            pair->dsp.setTempo(bpm, hasTempo);
            pair->dsp.setTransport(time);
        }
#endif
        hostBpm.store(hasTempo ? static_cast<float>(bpm) : 0.f, std::memory_order_relaxed);
#if JucePlugin_ProducesMidiOutput
        outgoing.begin();
        if (buffer.getNumSamples()>0 && (bypassed || releaseKeys)) {
            outgoing.release();
            releaseKeys=false;
        }
        kernel.events=bypassed ? nullptr : &outgoing;
#endif
        int cursor = 0;
#ifdef MUD_MIDI
        // Avoid constructing a MidiMessage on the audio thread for SysEx.
        for (const auto event : midi) {
            if (event.numBytes < 2) continue;
            const int type = event.data[0] & 0xf0;
            const int key = event.data[1] & 127;
            if (event.numBytes != (type==0xd0 ? 2 : 3)) continue;
            const int data = type==0xd0 ? key : (event.data[2] & 127);
            float value = data/127.f;
            int number;
            switch (type) {
                case 0x80: number=key; value=0; break;
                case 0x90: number=key; break;
                case 0xa0: number=258+key; break;
                case 0xb0: number=128+key; break;
                case 0xd0: number=257; break;
                case 0xe0: number=256; value=(key+128*data-8192)/8192.f; break;
                default: continue;
            }
            const int frame = std::clamp(event.samplePosition, cursor, buffer.getNumSamples());
            if (frame > cursor) process(buffer, bypassed, cursor, frame-cursor);
            cursor = frame;
            kernel.setMidi((event.data[0]&15)*512+number,value);
            const auto publishKey=[&](int n) {
                noteVelocity[size_t(n)].store(static_cast<unsigned char>(kernel.noteLevel(n)*127.f+.5f),
                                              std::memory_order_relaxed);
            };
            if (number<128) publishKey(key);
            else if (number==248 || number==251) {
                for (int n=0;n<128;++n) publishKey(n);
            } else continue;
            noteRevision.fetch_add(1,std::memory_order_release);
        }
        midi.clear();
#endif
        process(buffer, bypassed, cursor, buffer.getNumSamples()-cursor);
        if (prepared && buffer.getNumSamples() && buffer.getNumChannels()) observations.publish(kernel, bypassed);
#if JucePlugin_ProducesMidiOutput
        midi.clear();
        for (int i=0;i<outgoing.count;++i) {
            const auto& event=outgoing.events[i];
            midi.addEvent(event.data,3,event.frame);
        }
        kernel.events=nullptr;
        if (bypassed || outgoing.dropped) kernel.resetMidiOutput();
        if (outgoing.dropped) releaseKeys=true;
#endif
    }
    void process(AudioBuffer<float>& buffer, bool bypassed, int offset, int count) noexcept {
        if (count <= 0 || buffer.getNumChannels() == 0) return;
        if (!prepared) {
#ifdef MUD_STEMS
            for (int i=getMainBusNumOutputChannels(); i<getTotalNumOutputChannels(); ++i) buffer.clear(i,offset,count);
#endif
            return;
        }
        ScopedNoDenormals noDenormals;
        Values values {};
        if (!bypassed || Kernel::maxLatencySamples != 0) {
            const auto version = revision.load();
            for (size_t i = 0; i < parameterCount; ++i) values[i] = read(i);
            if (writers.load() || revision.load() != version) values = committed;
            else committed = values;
        }
        for (int end=offset+count; offset<end;) {
            int frames=end-offset;
            const auto* params=automation.read(values,offset,frames,[this](size_t i,float normal) {
                const auto v=controls[i]->convertFrom0to1(normal);
                return parameters[i].count ? parameters[i].choices[int(v)].value : v;
            });
            processSpan(buffer,bypassed,offset,frames,params,params!=values.data());
            offset+=frames;
        }
    }
    void processSpan(AudioBuffer<float>& buffer, bool bypassed, int offset, int count, const float* values, bool ramp) noexcept {
        // A bounce may override the live selection without changing the
        // host parameter, preset or automation lane.
        kernel.setOffline(isNonRealtime());
#ifdef MUD_SURROUND
        for (auto& pair : surround) pair->dsp.setOffline(isNonRealtime());
#endif
        auto* left = buffer.getWritePointer(0, offset);
        auto* right = getMainBusNumOutputChannels() > 1 ? buffer.getWritePointer(1, offset) : nullptr;
#ifdef MUD_SIDECHAIN
        int input = getMainBusNumInputChannels();
        for (int i=0; i<MUD_SIDECHAIN; ++i) {
            const int aux = getChannelCountOfBus(true,i+1);
            const auto* l = aux ? buffer.getReadPointer(input, offset) : nullptr;
            const auto* r = aux>1 ? buffer.getReadPointer(input+1, offset) : nullptr;
#if MUD_SIDECHAIN > 1
            kernel.setSidechain(l,r,i);
#else
            kernel.setSidechain(l,r);
#endif
            input += aux;
        }
#endif
#ifdef MUD_STEMS
        int output = getMainBusNumOutputChannels();
        for (int i=0; i<MUD_STEMS; ++i) {
            const int channels = getChannelCountOfBus(false,i+1);
            for (int c=0;c<2;++c) {
                kernel.stems[i][c] = !bypassed && c<channels ? buffer.getWritePointer(output+c,offset) : nullptr;
            }
            output += channels;
        }
#endif
        spectrum.process(left, right, count, [&]() noexcept {
            mainPair.process(left, right, count, values, ramp, bypassed);
        });
        if constexpr (Kernel::maxLatencySamples > Kernel::latencySamples) {
            const int nextLatency = kernel.currentLatency();
            if (nextLatency != activeLatency) {
                activeLatency = nextLatency;
                mainPair.setBypassLatency(activeLatency);
#ifdef MUD_SURROUND
                for (auto& pair : surround) pair->setBypassLatency(activeLatency);
#endif
                spectrum.latency = activeLatency;
                setLatencySamples(activeLatency);
            }
        }
#ifdef MUD_SURROUND
        int ch = 2;
        for (auto& pair : surround) {
            if (ch+1>=buffer.getNumChannels()) break;
            pair->process(buffer.getWritePointer(ch,offset), buffer.getWritePointer(ch+1,offset), count, values, ramp, bypassed);
            ch += 2;
        }
#endif
#ifdef MUD_STEMS
        // These channels can also hold auxiliary inputs. Clear them only
        // after advancing the wet processor during latency-matched bypass.
        if (bypassed)
            for (int i=getMainBusNumOutputChannels(); i<output; ++i) buffer.clear(i,offset,count);
#endif
    }

    struct Pair {
        Kernel dsp;
        std::vector<float> bypassRing;
        int maxBypassLatency = 0;
        int bypassLatency = 0;
        int bypassHead = 0;

        void prepare(double rate) {
            dsp.prepare(rate);
            if constexpr (Kernel::maxLatencySamples > 0) {
                maxBypassLatency = std::max(0, dsp.maxLatencyAt(rate));
                bypassLatency = std::clamp(dsp.latencyAt(rate), 0, maxBypassLatency);
                bypassRing.assign(size_t(4) * size_t(maxBypassLatency), 0.0f);
                bypassHead = 0;
            }
        }
        void setBypassLatency(int lat) noexcept {
            if constexpr (Kernel::maxLatencySamples > 0) {
                const int clamped = std::clamp(lat, 0, maxBypassLatency);
                if (clamped != bypassLatency) {
                    bypassLatency = clamped;
                    std::fill(bypassRing.begin(), bypassRing.end(), 0.0f);
                    bypassHead = 0;
                }
            }
        }
        void reset() noexcept {
            dsp.reset();
            std::fill(bypassRing.begin(), bypassRing.end(), 0.0f);
            bypassHead = 0;
        }
        void process(float* left, float* right, int count, const float* values, bool ramp, bool bypassed) noexcept {
            if constexpr (Kernel::maxLatencySamples > 0)
                advanceDry(left, right, count, values, ramp, bypassed);
            if (!bypassed) dsp.process(left, right, count, values, nullptr, nullptr, -1, ramp);
        }
        // JUCE delegates latency compensation to the plugin during bypass. Always
        // feed the dry ring, including active blocks. Keep the wet DSP state moving
        // on scratch audio during bypass so resuming doesn't replay old overlap.
        void advanceDry(float* left, float* right, int count, const float* values, bool ramp, bool bypassed) noexcept {
            const int latency = bypassLatency;
            if (!latency || maxBypassLatency <= 0) return;
            auto* base = bypassRing.data();
            const int stride = maxBypassLatency;
            auto* scratchL = base + 2 * stride;
            auto* scratchR = scratchL + stride;
            for (int offset = 0; offset < count;) {
                const int n = std::min(latency - bypassHead, count - offset);
                auto* dryL = base + bypassHead;
                auto* dryR = base + stride + bypassHead;
                if (bypassed) {
                    std::copy_n(left + offset, n, scratchL);
                    if (right) std::copy_n(right + offset, n, scratchR);
                    dsp.process(scratchL, right ? scratchR : nullptr, n, values + (ramp ? size_t(offset)*parameterCount : 0), nullptr, nullptr, -1, ramp);
#ifdef MUD_SIDECHAIN
                    dsp.advanceSidechain(n);
#endif
                    std::swap_ranges(dryL, dryL + n, left + offset);
                    if (right) std::swap_ranges(dryR, dryR + n, right + offset);
                    else std::copy_n(dryL, n, dryR);
                } else {
                    std::copy_n(left + offset, n, dryL);
                    std::copy_n((right ? right : left) + offset, n, dryR);
                }
                offset += n;
                bypassHead += n;
                if (bypassHead == latency) bypassHead = 0;
            }
        }
    };

    std::unique_ptr<AUBypass> auBypass;
    Pair mainPair;
    Kernel& kernel = mainPair.dsp;
#ifdef MUD_SURROUND
    std::vector<std::unique_ptr<Pair>> surround;
#endif
    int activeLatency = Kernel::latencySamples;
    bool prepared = false;
    JUCE_DECLARE_NON_COPYABLE_WITH_LEAK_DETECTOR(Processor)
};

void attach(AudioProcessor& processor, int id, void* queue, int count, GetPoint get) noexcept {
    auto& p=static_cast<Processor&>(processor);
    if (id<0 || size_t(id)>=parameterCount) return;
    auto& param=*p.controls[size_t(id)];
    p.automation.push({queue,get,count,id,param.getValue(),param.isDiscrete() || parameters[size_t(id)].count!=0});
}
void detach(AudioProcessor& processor) noexcept {
    static_cast<Processor&>(processor).automation.size=0;
}

static bool presented(const juce::Component& viewComponent) {
    if (!viewComponent.isShowing()) return false;
   #if JUCE_MAC
    // AU and VST3 hosts can hide their containing NSView while JUCE's
    // component remains visible. Check explicit hiding, not occlusion.
    const id view = static_cast<id>(viewComponent.getWindowHandle());
    static const auto hidden = sel_registerName("isHiddenOrHasHiddenAncestor");
    const auto query = reinterpret_cast<BOOL (*)(id, SEL)>(objc_msgSend);
    return view != nullptr && !query(view, hidden);
   #else
    return true;
   #endif
}

} // namespace mud::host
#include "NativeEditor.hpp"
namespace mud::host {

AudioProcessorEditor* Processor::createEditor() { return new Editor(*this); }
} // namespace mud::host

juce::AudioProcessor* JUCE_CALLTYPE createPluginFilter() {
    return new mud::host::Processor();
}
