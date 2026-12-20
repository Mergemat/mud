// One short-lived process per product format, with in-memory PCM only.
// The optional editor probe uses the same instance, controls and reference checks.
#include "Probe.h"
#include <juce_audio_formats/juce_audio_formats.h>
#include <AudioToolbox/AudioToolbox.h>
#include <dlfcn.h>
#include <mach-o/dyld.h>
#include <filesystem>
#include <iostream>
#include <map>

namespace mud::probe {
double elapsed(Clock::time_point start) {
    return std::chrono::duration<double, std::milli>(Clock::now() - start).count();
}

void require(bool ok, const String& reason) {
    if (!ok) throw std::runtime_error(reason.toStdString());
}

Buffer readWav(const String& path, int expected) {
    auto stream = File(path).createInputStream();
    require(stream != nullptr, "Cannot read " + path);
    std::unique_ptr<AudioFormatReader> reader(WavAudioFormat().createReaderFor(stream.release(), true));
    require(reader && reader->numChannels == 2 && reader->sampleRate == rate &&
            reader->usesFloatingPointData && reader->bitsPerSample == 32 && reader->lengthInSamples == expected,
            "Expected " + String(expected) + " stereo float32 frames at 48000 Hz in " + path);
    Buffer audio(2, expected);
    require(reader->read(&audio, 0, expected, 0, true, true), "Incomplete audio in " + path);
    for (int c = 0; c < 2; ++c)
        for (int i = 0; i < expected; ++i)
            if (!std::isfinite(audio.getSample(c, i)))
                throw std::runtime_error("Non-finite PCM in " + path.toStdString());
    return audio;
}

Buffer stimulus() {
    Buffer audio(2, frames);
    uint32_t seed = 1967;
    for (int i = 0; i < frames; ++i)
        for (int c = 0; c < 2; ++c) {
            seed = seed * 1664525u + 1013904223u;
            audio.setSample(c, i, i == 0 ? (c ? -0.23f : 0.39f) : float(seed >> 8) / 67108864.0f - 0.125f);
        }
    return audio;
}

bool mapped(const String& binary) {
    const auto path = binary.toStdString();
    for (uint32_t i = 0; i < _dyld_image_count(); ++i) {
        std::error_code error;
        const auto* image = _dyld_get_image_name(i);
        if (image && std::filesystem::equivalent(image, path, error)) return true;
    }
    return false;
}

void registerLocalAU(const var& job) {
    // Keep this handle alive as long as this private registration, until exit.
    auto* library = dlopen(job["binary"].toString().toRawUTF8(), RTLD_NOW | RTLD_LOCAL);
    if (!library) throw std::runtime_error(dlerror());
    auto factory = reinterpret_cast<AudioComponentFactoryFunction>(
        dlsym(library, job["factory"].toString().toRawUTF8()));
    require(factory != nullptr, "Missing AU factory");
    auto code = job["code"].toString();
    require(code.length() == 4, "Invalid AU code");
    AudioComponentDescription id {job["kind"].toString()=="instrument" ? kAudioUnitType_MusicDevice : job["kind"].toString()=="generator" ? kAudioUnitType_Generator : job["midi"] ? kAudioUnitType_MusicEffect : kAudioUnitType_Effect, ByteOrder::bigEndianInt(code.toRawUTF8()), 'MudA', 0, 0};
    auto name = (job["vendor"].toString() + ": " + job["name"].toString()).toCFString();
    auto local = AudioComponentRegister(&id, name, int(job["version"]), factory);
    CFRelease(name);
    require(local && AudioComponentFindNext(nullptr, &id) == local, "Could not select the process-local AU");
}

struct Control {
    String name;
    float initial, changed;
    int steps;
    AudioProcessorParameter* param = nullptr;
};

using Controls = std::map<String, Control>;

Controls expectedControls(const var& job) {
    Controls controls;
    auto* parameters = job["params"].getArray();
    require(parameters && parameters->size() <= 256, "Invalid parameter list");
    for (const auto& p : *parameters) {
        // Renaming a control changes its presentation but preserves the
        // numeric host automation ID and the parameter stored in presets.
        const auto key = p["id"].toString();
        const auto name = p.hasProperty("label") ? p["label"].toString() : key;
        const float lo = p["min"], hi = p["max"], initial = p["default"];
        require(key.isNotEmpty() && name.isNotEmpty() && lo < hi && initial >= lo && initial <= hi, "Invalid parameter " + name);
        float norm = (initial - lo) / (hi - lo);
        int steps = 0;
        if (auto* choices = p["choices"].getArray()) {
            steps = choices->size();
            int index = 0;
            while (index < steps && float((*choices)[index]["value"]) != initial) ++index;
            require(steps >= 2 && index < steps, "Invalid choices for " + name);
            norm = float(index) / float(steps-1);
        }
        const String id(key.hashCode() & 0x7fffffff);
        require(controls.emplace(id, Control{name, norm, norm < 0.5f ? 1.0f : 0.0f, steps}).second,
                "Duplicate parameter ID for " + name);
    }
    return controls;
}

// A parameterless AU may have no JUCE host-side bypass object. Exercise
// the actual AU property directly, including for effects with no controls.
void checkBypass(AudioPluginInstance& instance, bool enabled, bool set) {
    if (auto* client = instance.getAudioUnitClient()) {
        auto unit = client->getAudioUnitHandle();
        UInt32 value = enabled ? 1 : 0, size = sizeof(value);
        auto property = kAudioUnitProperty_BypassEffect;
        if (set)
            require(AudioUnitSetProperty(unit, property, kAudioUnitScope_Global, 0, &value, size) == noErr,
                    "Could not set AU bypass");
        value = 2;
        require(AudioUnitGetProperty(unit, property, kAudioUnitScope_Global, 0, &value, &size) == noErr &&
                size == sizeof(value) && value == UInt32(enabled), "Unexpected AU bypass state");
    } else {
        auto* param = instance.getBypassParameter();
        require(param != nullptr, "Missing VST3 bypass");
        if (set) param->setValue(enabled ? 1.0f : 0.0f);
        require(param->getValue() == float(enabled), "Unexpected VST3 bypass state");
    }
}

void checkControls(AudioPluginInstance& instance, Controls& controls) {
    for (auto& [id, control] : controls) control.param = nullptr;
    auto* bypass = instance.getBypassParameter();
    checkBypass(instance, false, false);
    for (auto* param : instance.getParameters()) {
        if (param == bypass) continue;
        auto* hosted = instance.getHostedParameter(param->getParameterIndex());
        auto label = param->getName(128);
        // JUCE exposes the VST3 preset selector as a separate 'prst' parameter.
        if (hosted && hosted->getParameterID()==String(0x70727374) && label=="Program") continue;
        // JUCE exposes a non-automatable VST3 mapping per MIDI CC/channel.
        if (instance.acceptsMidi() && hosted && !hosted->isAutomatable() && label.startsWith("MIDI CC ")) continue;
        require(hosted && hosted->isAutomatable(), "Unexpected non-automatable control " + label);
        auto it = controls.find(hosted->getParameterID());
        require(it != controls.end() && !it->second.param, "Unknown or duplicate parameter ID for " + label);
        auto& control = it->second;
        require(label == control.name || (label.length() >= 31 && control.name.startsWith(label)),
                "Parameter ID maps to " + label + " instead of " + control.name);
        require(std::abs(control.initial - param->getDefaultValue()) <= 2e-6f &&
                std::abs(control.initial - param->getValue()) <= 2e-6f, "Incorrect default for " + control.name);
        if (control.steps)
            require(param->getNumSteps() == control.steps, "Wrong number of choices for " + control.name);
        control.param = param;
    }
    for (const auto& [id, control] : controls)
        require(control.param != nullptr, "Missing parameter " + control.name);
}

void renderRange(AudioPluginInstance& instance, Buffer& audio, int start, int end) {
    MidiBuffer midi;
    ScopedNoDenormals flush;
    for (int i = start; i < end; i += block) {
        float silence[2][block] {};
        float* inputs[] = {audio.getWritePointer(0,i),audio.getWritePointer(1,i),silence[0],silence[1]};
        Buffer slice(inputs, std::max(2, instance.getTotalNumInputChannels()), std::min(block, end - i));
        instance.processBlock(slice, midi);
    }
}

Buffer render(AudioPluginInstance& instance, const Buffer& input) {
    Buffer output(input);
    renderRange(instance, output, 0, frames);
    return output;
}

Error::Error(const Buffer& output, const Buffer& reference, bool exact) {
    double magnitude = 0, power = 0;
    for (int c = 0; c < 2; ++c) {
        for (int i = 0; i < frames; ++i) {
            const double sample = reference.getSample(c, i);
            const double delta = std::abs(sample - output.getSample(c, i));
            if (!std::isfinite(delta)) throw std::runtime_error("Non-finite output at frame " + std::to_string(i));
            if (delta > peak) { peak = delta; frame = i; channel = c; }
            rms += delta * delta;
            magnitude = std::max(magnitude, std::abs(sample));
            power += sample * sample;
        }
    }
    rms = std::sqrt(rms / (2.0 * frames));
    const auto refRms = std::sqrt(power / (2.0 * frames));
    bool matches = exact ? peak == 0.0 :
        peak <= 2e-5 * std::max(1.0, magnitude) && rms <= 2e-6 * std::max(1.0, refRms);
    require(matches, String(exact ? "Bypass" : "Reference") + " PCM mismatch at frame " + String(frame)
            + " channel " + String(channel) + ", peak " + String(peak, 9) + ", RMS " + String(rms, 9));
}

struct TestClock final : AudioPlayHead {
    explicit TestClock(double bpm) { current.setBpm(bpm); current.setIsPlaying(true); }
    Optional<PositionInfo> getPosition() const override { return current; }
    PositionInfo current;
};

void validate(const var& job, DynamicObject& result) {
    const int latency = job["latency_samples"];
    require(latency >= 0 && latency <= 135247, "Invalid latency");
    auto controls = expectedControls(job);
    const bool reference = job.hasProperty("reference");
    auto input = reference ? readWav(job["input"].toString()) : stimulus();
    auto expected = reference ? readWav(job["reference"].toString()) : Buffer{};
    const auto started = Clock::now();
    const bool isAU = job.hasProperty("factory");
    if (isAU) registerLocalAU(job);
#if MUD_PROBE_EDITOR
    AudioUnitPluginFormat au;
    VST3PluginFormat vst;
#else
    AudioUnitPluginFormatHeadless au;
    VST3PluginFormatHeadless vst;
#endif
    AudioPluginFormat& format = isAU ? static_cast<AudioPluginFormat&>(au) : vst;
    OwnedArray<PluginDescription> found;
    format.findAllTypesForFile(found, job["target"].toString());
    require(found.size() == 1, "Expected a single loadable effect");
    const auto& desc = *found[0];
    const bool synth = job["kind"].toString()=="instrument";
    const bool outputOnly = synth || job["kind"].toString()=="generator";
    result.setProperty("instrument",desc.isInstrument);
    require(desc.name == job["name"].toString() && desc.manufacturerName == job["vendor"].toString() && (desc.isInstrument==synth || job["kind"].toString()=="generator"),
            "Unexpected effect " + desc.manufacturerName + " " + desc.name);

    TestClock clock(job.hasProperty("bpm") ? static_cast<double>(job["bpm"]) : 120.0);
    std::unique_ptr<AudioPluginInstance> effect;
    auto open = [&] {
        if (effect) { effect->releaseResources(); effect.reset(); }
        String error;
        effect = format.createInstanceFromDescription(desc, rate, block, error);
        require(effect != nullptr, "Cannot create effect: " + error);
        require(mapped(job["binary"].toString()), "Unexpected loaded executable");
        auto stereo = AudioChannelSet::stereo();
        AudioProcessor::BusesLayout layout {{stereo}, {stereo}};
        if (outputOnly) layout.inputBuses.clear();
        if (job["sidechain"]) layout.inputBuses.add(stereo);
        require(effect->setBusesLayout(layout), "Stereo bus rejected (inputs " + String(effect->getBusCount(true)) + ")");
        if (job["midi"]) require(effect->acceptsMidi(), "Missing MIDI input");
        effect->setProcessingPrecision(AudioProcessor::singlePrecision);
        effect->setPlayHead(&clock);
        effect->prepareToPlay(rate, block);
        require(effect->getTotalNumInputChannels() == (outputOnly ? 0 : job["sidechain"] ? 4 : 2) && effect->getTotalNumOutputChannels() == 2,
                "Expected two channels in each direction");
        require(effect->getLatencySamples() == latency,
                "Reported latency " + String(effect->getLatencySamples()) + " differs from " + String(latency));
        checkControls(*effect, controls);
    };

    open();
    result.setProperty("load_ms", elapsed(started));
#if MUD_PROBE_EDITOR
    if (job.hasProperty("rehearsal")) {
        rehearse(*effect, job, result);
        effect->releaseResources();
        result.setProperty("ok", true);
        return;
    }
#endif
    const auto began = Clock::now();
    const auto output = render(*effect, input);
    result.setProperty("render_ms", elapsed(began));
    Error comparison(output, reference ? expected : output, false);
    result.setProperty("finite", true);
    if (reference) {
        result.setProperty("max_abs", comparison.peak);
        result.setProperty("rms", comparison.rms);
        result.setProperty("frame", comparison.frame);
        result.setProperty("channel", comparison.channel);
    }

    if (job["presets"].size()>0) {
        const auto& bank=job["presets"];
        require(effect->getNumPrograms()==bank.size()+1,"Unexpected program count " + String(effect->getNumPrograms()));
        for (int i=0;i<bank.size();++i)
            require(effect->getProgramName(i+1)==bank[i]["name"].toString(),"Program name mismatch at "+String(i+1));
        result.setProperty("programs",effect->getNumPrograms());
    }
    if (job.hasProperty("ports_reference")) {
        open();
        auto renderPorts = [&]() {
        const bool aux = job["sidechain"];
        Buffer routed(2,frames);
        for (int pos=0;pos<frames;pos+=block) {
            const int n=std::min(block, frames-pos);
            Buffer chunk(aux?4:2,n);
            for (int ch=0;ch<2;++ch) {
                chunk.copyFrom(ch,0,input,ch,pos,n);
                if (aux) chunk.copyFrom(ch+2,0,input,1-ch,pos,n);
            }
            MidiBuffer events;
            if (job["midi"]) {
                if (pos==4096) events.addEvent(MidiMessage::noteOn(1,60,uint8(127)),19);
                if (pos==12288) events.addEvent(MidiMessage::noteOff(1,60),31);
            }
            effect->processBlock(chunk,events);
            for (int ch=0;ch<2;++ch) routed.copyFrom(ch,pos,chunk,ch,0,n);
        }
        return routed;
        };
        const auto routed=renderPorts();
        Error ports(routed,readWav(job["ports_reference"].toString()),false);
        result.setProperty("ports_max_abs",ports.peak);
        result.setProperty("ports_peak",routed.getMagnitude(0,frames));
#if MUD_PROBE_EDITOR
        if (job.hasProperty("sample_reference")) {
            open();
            attachSample(*effect,job);
            MemoryBlock recall;
            effect->getStateInformation(recall);
            const auto target=readWav(job["sample_reference"].toString());
            const auto actual=renderPorts();
            Error sample(actual,target,false);
            result.setProperty("sample_max_abs",sample.peak);
            result.setProperty("sample_peak",actual.getMagnitude(0,frames));
            open();
            effect->setStateInformation(recall.getData(),int(recall.getSize()));
            Error restored(renderPorts(),target,false);
            result.setProperty("sample_restore_max_abs",restored.peak);
        }
#endif
        open();
    }
    if (job.hasProperty("offline_reference")) {
        open();
        if (auto* auClient = effect->getAudioUnitClient()) {
            const UInt32 offline = 1;
            require(AudioUnitSetProperty(auClient->getAudioUnitHandle(), kAudioUnitProperty_OfflineRender,
                    kAudioUnitScope_Global, 0, &offline, sizeof(offline)) == noErr, "Could not enter AU offline mode");
        } else {
            effect->setNonRealtime(true);
        }
        const auto bounce = render(*effect, input);
        Error comparisonOffline(bounce, readWav(job["offline_reference"].toString()), false);
        for (const auto& [id, control] : controls)
            require(std::abs(control.param->getValue() - control.initial) <= 2e-5f, "Bounce changed " + control.name);
        result.setProperty("offline_max_abs", comparisonOffline.peak);
        open();
    }

    // Change all controls, flush a block for VST3, then restore into a fresh
    // instance. Empty-control products still need a serializable state.
    for (const auto& [id, control] : controls) {
        control.param->beginChangeGesture();
        control.param->setValueNotifyingHost(control.changed);
        control.param->endChangeGesture();
    }
    Buffer silent(std::max(2, effect->getTotalNumInputChannels()), block);
    silent.clear();
    MidiBuffer midi;
    effect->processBlock(silent, midi);
    MemoryBlock state;
    effect->getStateInformation(state);
    require(state.getSize() > 0 && state.getSize() <= 16 * 1024 * 1024, "Missing or oversized state");
    open();
    effect->setStateInformation(state.getData(), int(state.getSize()));
    for (const auto& [id, control] : controls)
        require(std::abs(control.param->getValue() - control.changed) <= 2e-5f, "State lost " + control.name);
    result.setProperty("state", true);
    result.setProperty("state_bytes", int(state.getSize()));

    // Always send the input through the wrapper. Do not assume the wet
    // signal must differ from dry, or even that the effect produces sound.
    checkBypass(*effect, true, true);
    auto bypassed = render(*effect, input);
    checkBypass(*effect, true, false);
    Buffer dry(2, frames);
    dry.clear();
    if (latency < frames) for (int c = 0; c < 2; ++c) dry.copyFrom(c, latency, input, c, 0, frames - latency);
    Error bypassError(bypassed, dry, true);
    checkBypass(*effect, false, true);
#if MUD_PROBE_EDITOR
    open();
    AudioProcessorParameter* param = nullptr;
    if (!controls.empty()) {
        const auto id = job["params"][0]["id"].toString();
        param = controls.at(String(id.hashCode() & 0x7fffffff)).param;
    }
    inspectEditor(*effect, param, job, input, result);
#endif
    effect->releaseResources();
    result.setProperty("bypass", true);
    result.setProperty("latency_samples", latency);
    result.setProperty("parameters", int(controls.size()));
    result.setProperty("ok", true);
}

int run() {
    try {
        juce::ScopedJuceInitialiser_GUI init;
        std::string line;
        std::getline(std::cin, line);
        auto job = juce::JSON::parse(juce::String::fromUTF8(line.c_str()));
        require(job.isObject(), "Invalid host probe job");
        juce::var report(new juce::DynamicObject());
        validate(job, *report.getDynamicObject());
        std::cout << juce::JSON::toString(report, true) << std::endl;
        return 0;
    } catch (const std::exception& e) {
        std::cerr << e.what() << std::endl;
        return 1;
    }
}
} // namespace mud::probe

#if !MUD_PROBE_EDITOR
int main() { return mud::probe::run(); }
#endif
