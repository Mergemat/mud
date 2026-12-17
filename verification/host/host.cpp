// One process per format and stimulus. Only the public hosting APIs see the product.
#include <juce_audio_processors_headless/juce_audio_processors_headless.h>
#include <juce_audio_formats/juce_audio_formats.h>
#include <AudioToolbox/AudioToolbox.h>
#include <dlfcn.h>
#include <mach-o/dyld.h>
#include <cmath>
#include <filesystem>
#include <functional>
#include <iostream>
#include <map>
#include <set>

using namespace juce;
using Audio = juce::AudioBuffer<float>;
using Controls = std::map<String, AudioPluginInstance::HostedParameter*>;

static void check(bool ok, const String& message)
{
    if (!ok) throw std::runtime_error(message.toStdString());
}

static Audio readWav(const File& file, int rate, int frames)
{
    auto stream = file.createInputStream();
    check(stream != nullptr, "Missing input " + file.getFullPathName());
    std::unique_ptr<AudioFormatReader> r(WavAudioFormat().createReaderFor(stream.release(), true));
    check(r && r->numChannels == 2 && r->sampleRate == rate && r->lengthInSamples == frames
            && r->bitsPerSample == 32 && r->usesFloatingPointData,
          "Expected stereo f32 WAV with matching rate and frame count in " + file.getFullPathName());
    Audio samples(2, frames);
    check(r->read(&samples, 0, frames, 0, true, true), "Could not read " + file.getFullPathName());
    return samples;
}

static void writeWav(const File& file, int rate, const Audio& samples)
{
    std::unique_ptr<OutputStream> stream = file.createOutputStream();
    check(stream != nullptr && stream->setPosition(0), "Cannot write " + file.getFullPathName());
    const auto options = AudioFormatWriterOptions().withSampleRate(rate).withNumChannels(2)
        .withBitsPerSample(32).withSampleFormat(AudioFormatWriterOptions::SampleFormat::floatingPoint);
    auto w = WavAudioFormat().createWriterFor(stream, options);
    check(w && w->writeFromAudioSampleBuffer(samples, 0, samples.getNumSamples()),
          "Could not write " + file.getFullPathName());
}

struct Error
{
    double peak = 0, rms = 0;
    int frame = 0, channel = 0;

    Error(const Audio& a, const Audio& b)
    {
        for (int c = 0; c < 2; ++c)
            for (int i = 0; i < a.getNumSamples(); ++i)
            {
                const auto e = std::abs(double(a.getSample(c, i)) - b.getSample(c, i));
                if (!std::isfinite(e))
                    throw std::runtime_error("Non-finite PCM at frame " + std::to_string(i)
                                             + ", channel " + std::to_string(c));
                if (e > peak) { peak = e; channel = c; frame = i; }
                rms += e * e;
            }
        rms = std::sqrt(rms / (2.0 * a.getNumSamples()));
    }

    var json() const
    {
        auto* o = new DynamicObject;
        o->setProperty("max_abs", peak);
        o->setProperty("rms", rms);
        o->setProperty("channel", channel);
        o->setProperty("frame", frame);
        return var(o);
    }
};

static Audio process(AudioPluginInstance& effect, const Audio& input, int block,
                     const std::function<void(int)>& beforeBlock = {})
{
    Audio output(input);
    MidiBuffer midi;
    ScopedNoDenormals flush;
    for (int i = 0; i < output.getNumSamples(); i += block)
    {
        if (beforeBlock) beforeBlock(i);
        Audio slice(output.getArrayOfWritePointers(), 2, i, std::min(block, output.getNumSamples() - i));
        // Never substitute a host dry copy, including when bypass is enabled.
        effect.processBlock(slice, midi);
    }
    return output;
}

static bool isLoaded(const String& binary)
{
    const auto expected = binary.toStdString();
    for (uint32_t i = 0; i < _dyld_image_count(); ++i)
    {
        std::error_code ec;
        if (auto* path = _dyld_get_image_name(i); path && std::filesystem::equivalent(path, expected, ec))
            return true;
    }
    return false;
}

// Optional uninstalled AUv2 smoke test. This association is private to this
// short-lived process. The normal registered AU path never loads a factory.
static void loadLocalAU(const var& job)
{
    // Keep the factory's code mapped until the process-local registration expires at exit.
    auto* library = dlopen(job["binary"].toString().toRawUTF8(), RTLD_NOW | RTLD_LOCAL);
    if (!library) throw std::runtime_error(dlerror());
    auto factory = reinterpret_cast<AudioComponentFactoryFunction>(
        dlsym(library, job["factory"].toString().toRawUTF8()));
    check(factory != nullptr, "Cannot resolve the AU factory from Info.plist");
    const auto code = job["code"].toString();
    check(code.length() == 4, "Expected a four-character AU subtype");
    const auto subtype = ByteOrder::bigEndianInt(code.toRawUTF8());
    const AudioComponentDescription d{ kAudioUnitType_Effect, subtype, 'Wave', 0, 0 };
    auto name = (job["vendor"].toString() + ": " + job["name"].toString()).toCFString();
    const auto component = AudioComponentRegister(&d, name, int(job["version"]), factory);
    CFRelease(name);
    check(component && AudioComponentFindNext(nullptr, &d) == component,
          "Could not select the process-local AU factory");
}

struct TempoSource final : AudioPlayHead
{
    explicit TempoSource(double bpm) { state.setBpm(bpm); state.setIsPlaying(true); }
    Optional<PositionInfo> getPosition() const override { return state; }
    PositionInfo state;
};

static PluginDescription discover(AudioPluginFormat& format, const var& job)
{
    const String target = job["target"].toString();
    if (job.hasProperty("factory")) loadLocalAU(job);
    OwnedArray<PluginDescription> found;
    format.findAllTypesForFile(found, target);
    check(found.size() == 1, "Expected exactly one loadable effect at " + target
          + (target.startsWith("AudioUnit:") ? " (check AU registration)" : ""));
    const auto& desc = *found[0];
    check(desc.name == job["name"].toString() && desc.manufacturerName == job["vendor"].toString() && !desc.isInstrument,
          "Wrong effect: " + desc.manufacturerName + " " + desc.name);
    return desc;
}

#include "Chain.h"

static void verify(const File& jobFile, DynamicObject& results)
{
    const auto job = JSON::parse(jobFile);
    if (job.hasProperty("chain"))
        return measureChain(jobFile.getParentDirectory(), job, results);
    const int rate = job["rate"], frames = job["frames"], block = job["block"];
    const int editFrame = job["edit_frame"], latency = job["expected_latency"];
    const auto* params = job["parameters"].getArray();
    const bool transparent = job["transparent"];
    check(params && params->isEmpty() == transparent && rate > 0 && block > 0 && frames > block,
          "Invalid QA job");
    check(!transparent || (latency == 0 && job["name"].toString() == "Trace"), "Unexpected monitor");
    check(editFrame > 0 && editFrame < frames && editFrame % block == 0, "Invalid automation offset");
    const auto dir = jobFile.getParentDirectory();
    auto read = [&](String name) { return readWav(dir.getSiblingFile(name + ".wav"), rate, frames); };
    const auto input = read("input"), defaults = read("default");
    const auto edited = transparent ? Audio() : read("edited");
    check(latency >= 0 && latency < frames, "Invalid expected latency");
    Audio dry(2, frames);
    dry.clear();
    for (int c = 0; c < 2; ++c)
        dry.copyFrom(c, latency, input, c, 0, frames - latency);
    if (transparent)
        check(Error(defaults, dry).peak == 0 && input.getMagnitude(0, frames) > 0.1f,
              "Expected a non-silent unaltered reference");
    else
        check(Error(defaults, dry).peak > 1e-4 && Error(edited, dry).peak > 1e-4
              && Error(edited, defaults).peak > 1e-4, "Reference failed to exercise wet or edited audio");

    VST3PluginFormatHeadless vst;
    AudioUnitPluginFormatHeadless au;
    const String target = job["target"].toString();
    AudioPluginFormat& format = target.startsWith("AudioUnit:") ? static_cast<AudioPluginFormat&>(au) : vst;
    const auto desc = discover(format, job);
    results.setProperty("juce", SystemStats::getJUCEVersion());
    results.setProperty("version", desc.version);
    results.setProperty("format", format.getName());

    TempoSource transport{double(job["bpm"])};
    std::map<String, String> ids;
    Controls controls;
    std::unique_ptr<AudioPluginInstance> plugin;
    // A parameterless AU can expose the standard property while a host
    // omits its proxy AudioProcessorParameter. Query the actual unit.
    auto monitorBypass = [&](bool set, UInt32 value=0) -> UInt32
    {
        if (auto* client = plugin->getAudioUnitClient())
        {
            auto unit = client->getAudioUnitHandle();
            constexpr auto property = kAudioUnitProperty_BypassEffect;
            if (set)
                check(AudioUnitSetProperty(unit, property, kAudioUnitScope_Global, 0, &value, sizeof(value)) == noErr,
                      "Cannot change AU bypass");
            UInt32 bytes = sizeof(value);
            check(AudioUnitGetProperty(unit, property, kAudioUnitScope_Global, 0, &value, &bytes) == noErr
                  && bytes == sizeof(value), "Cannot read AU bypass");
            return value;
        }
        auto* control = plugin->getBypassParameter();
        check(control && !target.startsWith("AudioUnit:"), "Missing monitor bypass");
        if (set) control->setValue(float(value));
        return control->getValue() > 0.5f ? 1 : 0;
    };
    auto expect = [&](const char* key, const String& stage)
    {
        for (const auto& p : *params)
        {
            const auto name = p["id"].toString();
            const auto value = controls.at(name)->getValue();
            check(std::abs(value - float(p[key])) <= 1e-6f, stage + " mismatch for " + name
                  + " (normalized " + String(value, 9) + ", expected " + p[key].toString() + ")");
        }
    };
    auto open = [&]
    {
        if (plugin) { plugin->releaseResources(); plugin.reset(); }
        String error;
        plugin = format.createInstanceFromDescription(desc, rate, block, error);
        check(plugin != nullptr, "Instantiation failed: " + error);
        check(isLoaded(job["binary"].toString()), "Loaded binary does not match " + job["binary"].toString());
        const auto stereo = AudioChannelSet::stereo();
        check(plugin->setBusesLayout({ { stereo }, { stereo } }), "Stereo layout rejected");
        plugin->setProcessingPrecision(AudioProcessor::singlePrecision);
        if (double(job["bpm"]) > 0) plugin->setPlayHead(&transport);
        plugin->prepareToPlay(rate, block);
        if (target.startsWith("AudioUnit:") && double(job["bpm"]) == 0)
        {
            // JUCE's test host supplies a 120 BPM fallback even without a
            // playhead. An absent AU tempo callback tests unsynced behavior.
            auto* client = plugin->getAudioUnitClient();
            check(client && client->getAudioUnitHandle(), "Missing AU handle");
            HostCallbackInfo none {};
            check(AudioUnitSetProperty(client->getAudioUnitHandle(), kAudioUnitProperty_HostCallbacks,
                                       kAudioUnitScope_Global, 0, &none, sizeof none) == noErr,
                  "Cannot disable fallback tempo");
        }
        check(plugin->getTotalNumInputChannels() == 2 && plugin->getTotalNumOutputChannels() == 2,
              "Expected stereo input and output");
        results.setProperty("latency_samples", plugin->getLatencySamples());
        check(plugin->getLatencySamples() == latency, "Incorrect reported latency");
        auto* bypass = plugin->getBypassParameter();
        check(transparent ? monitorBypass(false) == 0 : bypass && bypass->getValue() == 0,
              "Native bypass missing or unexpectedly enabled");
        controls.clear();
        std::set<String> unique;
        for (auto* param : plugin->getParameters())
        {
            if (param == bypass) continue;
            auto* hosted = plugin->getHostedParameter(param->getParameterIndex());
            const auto name = param->getName(128);
            check(hosted && hosted->isAutomatable() && controls.emplace(name, hosted).second,
                  "Unexpected, duplicate or non-automatable parameter " + name);
            const auto id = hosted->getParameterID();
            check(id.isNotEmpty() && unique.insert(id).second && ids.emplace(name, id).first->second == id,
                  "Missing, duplicate or unstable host ID for " + name);
        }
        check(controls.size() == size_t(params->size()), "Unexpected parameter count: " + String(controls.size()));
        for (const auto& p : *params)
        {
            const auto name = p["id"].toString();
            check(controls.count(name) != 0, "Missing parameter " + name);
            const auto value = controls.at(name)->getDefaultValue();
            check(std::abs(value - float(p["default"])) <= 1e-6f, "Incorrect default for " + name);
        }
        expect("default", "Fresh instance");
    };
    auto set = [&](const char* key)
    {
        for (const auto& p : *params)
        {
            auto& control = *controls.at(p["id"].toString());
            control.beginChangeGesture();
            control.setValueNotifyingHost(p[key]);
            control.endChangeGesture();
        }
    };
    auto compare = [&](const String& name, const Audio& out, const Audio& reference, bool exact)
    {
        const Error error(out, reference);
        results.setProperty(name, error.json());
        const bool matched = exact ? error.peak == 0 : error.peak <= 2e-6 && error.rms <= 2e-7;
        check(matched, name + " PCM mismatch at frame " + String(error.frame)
              + ", channel " + String(error.channel) + ", peak " + String(error.peak, 10)
              + ", RMS " + String(error.rms, 10));
    };
    auto render = [&](const String& name, const Audio& reference)
    {
        auto out = process(*plugin, input, block, [&](int frame)
        {
            if (frame == editFrame && name == "automated") set("edited");
        });
        writeWav(dir.getChildFile(name + ".wav"), rate, out);
        compare(name, out, reference, transparent || name == "bypass");
        return out;
    };

    open();
    auto* hostIDs = new DynamicObject;
    for (const auto& [name, id] : ids) hostIDs->setProperty(name, id);
    results.setProperty("host_ids", var(hostIDs));
    const auto wet = render("default", defaults);
    if (transparent)
    {
        // A meter has no preset parameters. Demand bit-exact audio before
        // and after state restoration and both sides of the bypass switch.
        MemoryBlock state;
        plugin->getStateInformation(state);
        check(state.getSize() > 0, "Empty monitor state");
        results.setProperty("state_bytes", int(state.getSize()));
        open();
        plugin->setStateInformation(state.getData(), int(state.getSize()));
        render("recall", dry);
        check(monitorBypass(true, 1) == 1, "Could not engage bypass");
        render("bypass", dry);
        check(monitorBypass(false) == 1, "Bypass failed to engage");
        check(monitorBypass(true, 0) == 0, "Could not disengage bypass");
        render("resumed", dry);
        check(monitorBypass(false) == 0, "Bypass failed to disengage");
        plugin->releaseResources();
        return;
    }

    for (const auto* endpoint : { "minimum", "maximum" })
    {
        open();
        set(endpoint);
        const auto out = render(endpoint, read(endpoint));
        expect(endpoint, endpoint);
        // A unity spectral mask still includes FFT and overlap-add roundoff.
        // Ember minimum also applies -24 dB trim and filters the input.
        if (bool(job["minimum_is_dry"]) && String(endpoint) == "minimum") compare("zero_mix_vs_dry", out, dry, latency == 0);
    }

    open();
    const auto automated = read("automated");
    check(Error(automated, defaults).peak > 1e-4 && Error(automated, edited).peak > 1e-4,
          "Automation reference did not exercise a transition");
    render("automated", automated);
    expect("edited", "Automation");

    open();
    set("edited");
    const auto live = render("edited", edited);
    expect("edited", "Edit");
    MemoryBlock state;
    plugin->getStateInformation(state);
    check(state.getSize() > 0, "Empty state");
    results.setProperty("state_bytes", int(state.getSize()));
    set("default");
    // VST3 changes reach the processor on the next process call.
    Audio first(2, block);
    first.clear();
    MidiBuffer midi;
    plugin->processBlock(first, midi);
    expect("default", "Mutation");
    plugin->setStateInformation(state.getData(), int(state.getSize()));
    expect("edited", "In-place recall");

    open();
    plugin->setStateInformation(state.getData(), int(state.getSize()));
    expect("edited", "Fresh recall");
    const auto recalled = render("recall", edited);
    compare("recall_vs_live", recalled, live, true);
    open();
    auto& bypass = *plugin->getBypassParameter();
    bypass.setValue(1.0f);
    render("bypass", dry);
    check(bypass.getValue() == 1.0f, "Bypass failed to engage");
    bypass.setValue(0.0f);
    const auto resumed = process(*plugin, input, block);
    const auto delta = Error(resumed, dry).peak;
    check(bypass.getValue() == 0.0f && delta > 1e-4, "Effect did not resume after bypass");
    results.setProperty("resumed_max_diff_from_dry", delta);
    if (latency > 0)
    {
        // Compare through two transitions, one block long
        // and one longer than the pipeline delay. The independent wet render never switched bypass.
        const auto start = ((latency + rate / 8) / block) * block;
        const auto second = start + 3 * block;
        const auto end = second + (latency / block + 3) * block;
        check(start > latency && end < frames, "Invalid transition schedule");
        Audio expected(wet);
        for (int c = 0; c < 2; ++c)
        {
            expected.copyFrom(c, start, dry, c, start, block);
            expected.copyFrom(c, second, dry, c, second, end - second);
        }
        check(Error(wet, expected).peak > 1e-4, "Bypass switches would be inaudible to the probe");
        open();
        auto& toggle = *plugin->getBypassParameter();
        auto switched = process(*plugin, input, block, [&](int frame)
        {
            if (frame == start || frame == second) toggle.setValue(1.0f);
            if (frame == start + block || frame == end) toggle.setValue(0.0f);
        });
        writeWav(dir.getChildFile("switched.wav"), rate, switched);
        compare("bypass_transitions", switched, expected, true);
        if (target.startsWith("AudioUnit:"))
        {
            auto* client = plugin->getAudioUnitClient();
            check(client && client->getAudioUnitHandle(), "Missing AU handle");
            auto unit = client->getAudioUnitHandle();
            // The final non-zero input sample sits in the primed dry ring.
            // A host reset immediately after enabling bypass must clear it.
            toggle.setValue(1.0f);
            auto readBypass = [&]
            {
                UInt32 size = sizeof(UInt32), enabled = 0;
                check(AudioUnitGetProperty(unit, kAudioUnitProperty_BypassEffect, kAudioUnitScope_Global,
                                           0, &enabled, &size) == noErr && size == sizeof(UInt32),
                      "Could not read AU bypass");
                return enabled;
            };
            check(readBypass() == 1, "AU did not expose active bypass");
            check(AudioUnitReset(unit, kAudioUnitScope_Global, 0) == noErr, "AU reset failed in bypass");
            compare("au_reset_bypassed", process(*plugin, input, block), dry, true);
            MemoryBlock bypassState;
            plugin->getStateInformation(bypassState);
            check(bypassState.getSize() > 0, "Empty AU state in bypass");
            toggle.setValue(0.0f);
            check(readBypass() == 0, "Failed to switch AU bypass off");
            check(AudioUnitReset(unit, kAudioUnitScope_Global, 0) == noErr, "AU reset failed when active");
            compare("au_reset_active", process(*plugin, input, block), wet, true);

            // Loading a saved bypass property must never swallow a later real reset.
            plugin->setStateInformation(bypassState.getData(), int(bypassState.getSize()));
            check(readBypass() == 1, "AU bypass state was not restored");
            check(AudioUnitReset(unit, kAudioUnitScope_Global, 0) == noErr, "AU reset failed after recall");
            compare("au_bypass_recall", process(*plugin, input, block), dry, true);
        }
    }
    plugin->releaseResources();
}

int main(int argc, char** argv)
{
    ScopedJuceInitialiser_GUI init; // JUCE message manager only. No editor, window or audio device.
    var report(new DynamicObject);
    auto& object = *report.getDynamicObject();
    try
    {
        check(argc == 2, "Usage: wave-host-qa /absolute/path/to/job.json");
        verify(File(argv[1]), object);
    }
    catch (const std::exception& e)
    {
        object.setProperty("error", String(e.what()));
    }
    std::cout << JSON::toString(report, true) << std::endl;
    return report.hasProperty("error") ? 1 : 0;
}
