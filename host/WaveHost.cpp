// Only this host adapter depends on JUCE. The kernel and compiler are host-neutral.
#include <juce_audio_processors/juce_audio_processors.h>
#include <juce_gui_extra/juce_gui_extra.h>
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
#include "Scope.hpp"

namespace wave::host {
using namespace juce;
constexpr auto parameterCount = parameters.size();
using Values = std::array<float, parameterCount>;

// JUCE AUv2 invokes Reset synchronously on entering bypass. The host must
// still be able to clear the pipeline with an explicit AudioUnitReset. Use
// the wrapper's private property callback to identify just its own reset.
// This control is intentionally absent from the public effect parameters.
class AUBypass final : public AudioParameterBool {
public:
    AUBypass() : AudioParameterBool(ParameterID("wave.au.bypass", 1), "Bypass", false) {}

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

class Processor final : public AudioProcessor {
public:
    Processor() : AudioProcessor(BusesProperties()
        .withInput("Input", AudioChannelSet::stereo(), true)
        .withOutput("Output", AudioChannelSet::stereo(), true)) {
        setLatencySamples(Kernel::latencySamples);
        if constexpr (Kernel::latencySamples > 0)
            if (wrapperType == wrapperType_AudioUnit) auBypass = std::make_unique<AUBypass>();
        for (size_t i = 0; i < parameterCount; ++i) {
            const auto& p = parameters[i];
            if (p.count) {
                StringArray labels;
                for (int j = 0; j < p.count; ++j) labels.add(p.choices[j].label);
                controls[i] = new AudioParameterChoice(ParameterID(p.id, 1), p.label, labels, p.index(p.initial));
            } else {
                const auto unit = String(p.unit) == "Float" ? String() : String(p.unit);
                controls[i] = new AudioParameterFloat(ParameterID(p.id, 1), p.label,
                    NormalisableRange<float>(p.minimum, p.maximum), p.initial,
                    AudioParameterFloatAttributes().withLabel(unit));
            }
            addParameter(controls[i]); // Transfers ownership to AudioProcessor.
        }
    }

    const String getName() const override { return JucePlugin_Name; }
    bool acceptsMidi() const override { return false; }
    bool producesMidi() const override { return false; }
    bool isMidiEffect() const override { return false; }
    double getTailLengthSeconds() const override { return tailSeconds; }
    int getNumPrograms() override { return 1; }
    int getCurrentProgram() override { return 0; }
    void setCurrentProgram(int) override {}
    const String getProgramName(int) override { return "Default"; }
    void changeProgramName(int, const String&) override {}
    bool hasEditor() const override { return true; }
    AudioProcessorEditor* createEditor() override;
    AudioProcessorParameter* getBypassParameter() const override { return auBypass.get(); }

    bool isBusesLayoutSupported(const BusesLayout& layout) const override {
        const auto& main = layout.getMainOutputChannelSet();
        return (main == AudioChannelSet::mono() || main == AudioChannelSet::stereo())
            && main == layout.getMainInputChannelSet();
    }

    void prepareToPlay(double rate, int) override {
        prepared = false;
        // A property set before initialization has no paired wrapper reset.
        if (auBypass) auBypass->consumeEntryReset();
        if (!std::isfinite(rate) || rate < 1 || rate > 768000) return;
        try {
            kernel.prepare(rate);
            if constexpr (Kernel::latencySamples > 0) {
                bypassRing.assign(4 * Kernel::latencySamples, 0.0f);
                bypassHead = 0;
            }
        } catch (const std::bad_alloc&) {
            // Keep the bus in pass-through if the requested delay memory cannot
            // be prepared. Never propagate an allocation exception into a DAW.
            return;
        }
        setLatencySamples(Kernel::latencySamples);
        hostBpm.store(0.f, std::memory_order_relaxed);
        scope.prepare(rate);
        spectrum.prepare(rate);
        prepared = true;
    }

    void reset() override {
        if (auBypass && auBypass->consumeEntryReset()) return;
        if (prepared) {
            kernel.reset();
            std::fill(bypassRing.begin(), bypassRing.end(), 0.0f);
            bypassHead = 0;
        }
        scope.reset();
        spectrum.reset();
    }
    void releaseResources() override {
        prepared = false;
        scope.reset();
        spectrum.reset();
    }

    void processBlock(AudioBuffer<float>& buffer, MidiBuffer&) override {
        process(buffer, auBypass && auBypass->get());
    }
    void processBlockBypassed(AudioBuffer<float>& buffer, MidiBuffer&) override {
        process(buffer, true);
    }

    // Store physical values by stable ID. Reordering declarations preserves state.
    void getStateInformation(MemoryBlock& dest) override {
        XmlElement state("WaveState");
        state.setAttribute("version", 1);
        if (auBypass) state.setAttribute("auBypass", auBypass->get());
        state.setAttribute("product", static_cast<int>(JucePlugin_PluginCode));
        for (size_t i = 0; i < parameterCount; ++i) {
            auto* entry = state.createNewChildElement("Value");
            entry->setAttribute("id", parameters[i].id);
            entry->setAttribute("v", static_cast<double>(read(i)));
        }
        copyXmlToBinary(state, dest);
    }

    void setStateInformation(const void* data, int size) override {
        if (data == nullptr || size <= 0 || size > 16 * 1024 * 1024) return;
        const auto state = getXmlFromBinary(data, size);
        if (!state || !state->hasTagName("WaveState") || state->getIntAttribute("version") != 1
            || state->getIntAttribute("product") != static_cast<int>(JucePlugin_PluginCode)) return;
        if (auBypass && state->hasAttribute("auBypass"))
            auBypass->restore(state->getBoolAttribute("auBypass"));
        for (const auto* entry : state->getChildWithTagNameIterator("Value")) {
            const auto id = entry->getStringAttribute("id");
            for (size_t i = 0; i < parameterCount; ++i) {
                if (id == parameters[i].id) {
                    set(i, entry->getDoubleAttribute("v", parameters[i].initial));
                    break;
                }
            }
        }
    }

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
    Scope scope;
    SpectrumQueue spectrum;
    std::array<RangedAudioParameter*, parameterCount> controls {};
private:
    void process(AudioBuffer<float>& buffer, bool bypassed) noexcept {
        const auto count = buffer.getNumSamples();
        if (!prepared || count <= 0 || buffer.getNumChannels() == 0) return;
        ScopedNoDenormals noDenormals;
        double bpm = 0.0;
        if (auto* playHead = getPlayHead())
            if (auto position = playHead->getPosition())
                bpm = position->getBpm().orFallback(0.0);
        const bool hasTempo = bpm >= 1.0 && bpm <= 1000.0;
        kernel.setTempo(bpm, hasTempo);
        hostBpm.store(hasTempo ? static_cast<float>(bpm) : 0.f, std::memory_order_relaxed);
        Values values;
        if (!bypassed || Kernel::latencySamples != 0)
            for (size_t i = 0; i < parameterCount; ++i) values[i] = read(i);
        // A bounce may override the live selection without changing the
        // host parameter, preset or automation lane.
        if constexpr (offlineFactor != 0)
            if (isNonRealtime()) values[offlineSelector] = float(offlineFactor);
        auto* left = buffer.getWritePointer(0);
        auto* right = buffer.getNumChannels() > 1 ? buffer.getWritePointer(1) : nullptr;
        spectrum.process(left, right, count, [&]() noexcept {
            if constexpr (Kernel::latencySamples > 0)
                advanceDry(left, right, count, values, bypassed);
            if (!bypassed) kernel.process(left, right, count, values.data());
        });
        scope.push(left, right ? right : left, count);
    }

    // JUCE delegates latency compensation to the plugin during bypass. Always
    // feed the dry ring, including active blocks. Keep the wet DSP state moving
    // on scratch audio during bypass so resuming doesn't replay old overlap.
    void advanceDry(float* left, float* right, int count, const Values& values, bool bypassed) noexcept {
        constexpr int latency = Kernel::latencySamples;
        if constexpr (latency == 0) return;
        auto* base = bypassRing.data();
        auto* scratchL = base + 2 * latency;
        auto* scratchR = scratchL + latency;
        for (int offset = 0; offset < count;) {
            const int n = std::min(latency - bypassHead, count - offset);
            auto* dryL = base + bypassHead;
            auto* dryR = dryL + latency;
            if (bypassed) {
                std::copy_n(left + offset, n, scratchL);
                if (right) std::copy_n(right + offset, n, scratchR);
                kernel.process(scratchL, right ? scratchR : nullptr, n, values.data());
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

    std::unique_ptr<AUBypass> auBypass;
    std::vector<float> bypassRing;
    int bypassHead = 0;
    Kernel kernel;
    bool prepared = false;
    JUCE_DECLARE_NON_COPYABLE_WITH_LEAK_DETECTOR(Processor)
};

// Only the compiled, in-memory document may navigate a native-enabled view.
class LocalBrowser final : public WebBrowserComponent {
public:
    using WebBrowserComponent::WebBrowserComponent;
    bool pageAboutToLoad(const String& url) override {
        return url == getResourceProviderRoot() || url == "about:blank";
    }
    void newWindowAttemptingToLoad(const String&) override {}
};

class Editor final : public AudioProcessorEditor, private Timer {
public:
    explicit Editor(Processor& p) : AudioProcessorEditor(p), source(p),
        browser(WebBrowserComponent::Options()
            .withNativeIntegrationEnabled()
            .withKeepPageLoadedWhenBrowserIsHidden()
            .withResourceProvider(resource)
            .withEventListener("waveEdit", [this](const var& event) { edit(event); })) {
        setOpaque(true);
        addAndMakeVisible(browser);
        setResizable(true, true);
        setResizeLimits(640, 400, 2400, 1600);
        setSize(900, 560);
        browser.goToURL(WebBrowserComponent::getResourceProviderRoot());
        startTimer(34);
    }

    ~Editor() override {
        stopTimer();
        ++page;
        source.scope.setActive(false);
        analysis.show(false);
        finishEdits();
    }
    void paint(Graphics& g) override { g.fillAll(Colours::black); }
    void resized() override { browser.setBounds(getLocalBounds()); }
    void visibilityChanged() override {
        if (!isShowing()) {
            source.scope.setActive(false);
            analysis.show(false);
            finishEdits();
        }
    }
    void parentHierarchyChanged() override {
        // AU can move the same editor into a fresh native view on an
        // immediate reopen, without changing the component's visible bit.
        visibilityChanged();
    }

private:
    bool presented() const {
        if (!isShowing()) return false;
       #if JUCE_MAC
        // AU and VST3 hosts can hide their containing NSView while JUCE's
        // component remains visible. Check explicit hiding, not occlusion.
        const auto view = static_cast<id>(getWindowHandle());
        static const auto hidden = sel_registerName("isHiddenOrHasHiddenAncestor");
        const auto query = reinterpret_cast<BOOL (*)(id, SEL)>(objc_msgSend);
        return view != nullptr && !query(view, hidden);
       #else
        return true;
       #endif
    }

    static std::optional<WebBrowserComponent::Resource> resource(const String& path) {
        if (path != "/") return std::nullopt;
        const auto* bytes = reinterpret_cast<const std::byte*>(editorHTML);
        return WebBrowserComponent::Resource{{bytes, bytes + std::strlen(editorHTML)}, "text/html"};
    }

    void finishEdits() {
        for (size_t i = 0; i < parameterCount; ++i)
            if (std::exchange(dragging[i], false)) source.controls[i]->endChangeGesture();
    }

    void edit(const var& event) {
        if (!event.isObject()) return;
        const auto type = event["type"].toString();
        if (type == "ready") {
            finishEdits();
            ++page;
            pending = freshFrame = false;
            source.scope.reset();
            analysis.demand(false, presented());
            ready = true;
            send(true);
            return;
        }
        if (type == "spectrum") {
            const auto value = event["value"];
            if (ready && (value.isInt() || value.isDouble() || value.isInt64())) {
                const double v = value;
                if (v == 0 || v == 1) {
                    analysis.demand(v == 1, presented());
                    sent = false; // Acknowledge the subscription even before the next audio block.
                }
            }
            return;
        }
        const auto id = event["id"].toString();
        for (size_t i = 0; i < parameterCount; ++i) {
            if (id != parameters[i].id) continue;
            auto& control = *source.controls[i];
            if (type == "begin") {
                if (!std::exchange(dragging[i], true)) control.beginChangeGesture();
            } else if (type == "end") {
                if (std::exchange(dragging[i], false)) control.endChangeGesture();
                // The browser deliberately ignores host changes while dragging.
                // A final refresh must deliver any automation it missed.
                sent = false;
            } else if (type == "set") {
                const auto value = event["value"];
                if (!(value.isDouble() || value.isInt() || value.isInt64())) return;
                if (!dragging[i]) control.beginChangeGesture();
                source.set(i, static_cast<double>(value));
                if (!dragging[i]) {
                    control.endChangeGesture();
                    sent = false;
                }
            }
            break;
        }
    }

    void timerCallback() override {
        send(false);
        const int interval = analysis.intervalMs();
        if (getTimerInterval() != interval) startTimer(interval);
    }
    void send(bool force) {
        const bool visible = ready && presented();
        source.scope.setActive(visible);
        analysis.show(visible);
        if (!visible) {
            if (ready) finishEdits();
            sent = freshFrame = false;
            return;
        }

        if (source.scope.drain(frame, freshFrame)) {
            freshFrame = true;
            lastFrame = Time::getMillisecondCounter();
        } else if (Time::getMillisecondCounter() - lastFrame > frame.holdMs) {
            // A stopped transport delivers no callbacks. Hold the trace through
            // normal large-block gaps and clear it once the transport is idle.
            frame = {};
            freshFrame = false;
        }
        const auto spectrum = analysis.poll(Time::getMillisecondCounterHiRes(), !pending);
        if (pending) return;

        Values now;
        for (size_t i = 0; i < parameterCount; ++i) now[i] = source.read(i);
        // A short silent block can leave older samples in the trace. Keep
        // updating it until the entire rolling window has gone quiet.
        const auto silent = frame.left == 0 && frame.right == 0 &&
            std::all_of(frame.samples.begin(), frame.samples.end(), [](float sample) { return sample == 0; });
        auto bpm = source.hostBpm.load(std::memory_order_relaxed);
        if (!spectrum && !force && sent && now == previous && bpm == previousBpm && silent == wasSilent && (!freshFrame || silent)) return;
        previousBpm = bpm;
        previous = now;
        sent = true;
        freshFrame = false;
        wasSilent = silent;
        auto values = std::make_unique<DynamicObject>();
        for (size_t i = 0; i < parameterCount; ++i)
            values->setProperty(parameters[i].id, now[i]);
        Array<var> samples;
        samples.ensureStorageAllocated(static_cast<int>(frame.samples.size()));
        for (float value : frame.samples) samples.add(value);
        auto payload = std::make_unique<DynamicObject>();
        payload->setProperty("values", var(values.release()));
        payload->setProperty("bpm", bpm);
        payload->setProperty("peak", Array<var>{frame.left, frame.right});
        payload->setProperty("scope", std::move(samples));
        if (spectrum) payload->setProperty("analysis", *spectrum);
        // JUCE's emitEventIfBrowserIsVisible enqueues an evaluation without
        // exposing its completion. Invoke the same backend event with a JSON
        // string argument so only one state can be in flight per document.
        const auto json = JSON::toString(var(payload.release()), true);
        const auto script = "window.__JUCE__.backend.emitByBackend('waveState',"
            + JSON::toString(var(json), true) + ");true;";
        pending = true;
        browser.evaluateJavascript(script, [self = Component::SafePointer<Editor>(this), id = page]
                                   (WebBrowserComponent::EvaluationResult result) {
            if (auto* editor = self.getComponent(); editor && editor->page == id) {
                editor->pending = false;
                if (result.getError()) editor->sent = false;
            }
        });
    }

    Processor& source;
    std::array<bool, parameterCount> dragging {};
    float previousBpm = 0.f;
    Values previous {};
    Scope::Frame frame;
    SpectrumView<Kernel::latencySamples> analysis { source.spectrum };
    uint32 lastFrame = 0;
    std::uint64_t page = 0;
    bool pending = false, freshFrame = false;
    bool ready = false, sent = false, wasSilent = true;
    LocalBrowser browser;
    JUCE_DECLARE_NON_COPYABLE_WITH_LEAK_DETECTOR(Editor)
};

AudioProcessorEditor* Processor::createEditor() { return new Editor(*this); }
} // namespace wave::host

juce::AudioProcessor* JUCE_CALLTYPE createPluginFilter() {
    return new wave::host::Processor();
}
