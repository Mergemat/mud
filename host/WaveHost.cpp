// Only this host adapter depends on JUCE. The kernel and compiler are host-neutral.
#include <juce_audio_processors/juce_audio_processors.h>
#include <juce_gui_extra/juce_gui_extra.h>
#include <array>
#include <cmath>
#include <cstring>
#include "plugin.hpp"
#include "Scope.hpp"

namespace wave::host {
using namespace juce;
constexpr auto parameterCount = parameters.size();
using Values = std::array<float, parameterCount>;

class Processor final : public AudioProcessor {
public:
    Processor() : AudioProcessor(BusesProperties()
        .withInput("Input", AudioChannelSet::stereo(), true)
        .withOutput("Output", AudioChannelSet::stereo(), true)) {
        for (size_t i = 0; i < parameterCount; ++i) {
            const auto& p = parameters[i];
            const auto label = String(p.unit) == "Float" ? String() : String(p.unit);
            controls[i] = new AudioParameterFloat(ParameterID(p.id, 1), p.id,
                NormalisableRange<float>(p.minimum, p.maximum), p.initial,
                AudioParameterFloatAttributes().withLabel(label));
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

    bool isBusesLayoutSupported(const BusesLayout& layout) const override {
        const auto& main = layout.getMainOutputChannelSet();
        return (main == AudioChannelSet::mono() || main == AudioChannelSet::stereo())
            && main == layout.getMainInputChannelSet();
    }

    void prepareToPlay(double rate, int) override {
        prepared = false;
        if (!std::isfinite(rate) || rate < 1 || rate > 768000) return;
        try {
            kernel.prepare(rate);
        } catch (const std::bad_alloc&) {
            // Keep the bus in pass-through if the requested delay memory cannot
            // be prepared. Never propagate an allocation exception into a DAW.
            return;
        }
        scope.prepare(rate);
        prepared = true;
    }

    void reset() override { if (prepared) kernel.reset(); }
    void releaseResources() override { prepared = false; }

    void processBlock(AudioBuffer<float>& buffer, MidiBuffer&) override {
        const auto count = buffer.getNumSamples();
        if (!prepared || count <= 0 || buffer.getNumChannels() == 0) return;
        ScopedNoDenormals noDenormals;
        Values values;
        for (size_t i = 0; i < parameterCount; ++i) values[i] = read(i);
        auto* left = buffer.getWritePointer(0);
        auto* right = buffer.getNumChannels() > 1 ? buffer.getWritePointer(1) : nullptr;
        kernel.process(left, right, count, values.data());
        scope.push(left, right ? right : left, count);
    }

    // Store physical values by stable ID. Reordering declarations preserves state.
    void getStateInformation(MemoryBlock& dest) override {
        XmlElement state("WaveState");
        state.setAttribute("version", 1);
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
        const auto v = controls[i]->get();
        return std::isfinite(v) ? std::clamp(v, p.minimum, p.maximum) : p.initial;
    }

    void set(size_t i, double value) {
        if (!std::isfinite(value)) return;
        const auto& p = parameters[i];
        const auto bounded = std::clamp(static_cast<float>(value), p.minimum, p.maximum);
        auto& c = *controls[i];
        const auto normalized = c.convertTo0to1(bounded);
        if (c.get() != bounded) c.setValueNotifyingHost(normalized);
    }

    Scope scope;
    std::array<AudioParameterFloat*, parameterCount> controls {};
private:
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
        startTimerHz(30);
    }

    ~Editor() override {
        stopTimer();
        source.scope.setActive(false);
        finishEdits();
    }
    void paint(Graphics& g) override { g.fillAll(Colours::black); }
    void resized() override { browser.setBounds(getLocalBounds()); }
    void visibilityChanged() override {
        if (!isShowing()) {
            source.scope.setActive(false);
            finishEdits();
        }
    }

private:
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
            ready = true;
            send(true);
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

    void timerCallback() override { send(false); }
    void send(bool force) {
        const bool visible = ready && isShowing();
        source.scope.setActive(visible);
        if (!visible) { sent = false; return; }

        Values now;
        for (size_t i = 0; i < parameterCount; ++i) now[i] = source.read(i);
        const bool fresh = source.scope.drain(frame);
        if (fresh) {
            lastFrame = Time::getMillisecondCounter();
        } else if (Time::getMillisecondCounter() - lastFrame > 120) {
            // A stopped transport delivers no callbacks. Hold the trace through
            // normal large-block gaps and clear it once the transport is idle.
            frame = {};
        }
        const auto silent = frame.left == 0 && frame.right == 0;
        if (!force && sent && now == previous && silent == wasSilent && (!fresh || silent)) return;
        previous = now;
        sent = true;
        wasSilent = silent;
        auto values = std::make_unique<DynamicObject>();
        for (size_t i = 0; i < parameterCount; ++i)
            values->setProperty(parameters[i].id, now[i]);
        Array<var> samples;
        samples.ensureStorageAllocated(static_cast<int>(frame.samples.size()));
        for (float value : frame.samples) samples.add(value);
        auto payload = std::make_unique<DynamicObject>();
        payload->setProperty("values", var(values.release()));
        payload->setProperty("peak", Array<var>{frame.left, frame.right});
        payload->setProperty("scope", std::move(samples));
        browser.emitEventIfBrowserIsVisible("waveState", var(payload.release()));
    }

    Processor& source;
    std::array<bool, parameterCount> dragging {};
    Values previous {};
    Scope::Frame frame;
    uint32 lastFrame = 0;
    bool ready = false, sent = false, wasSilent = true;
    LocalBrowser browser;
    JUCE_DECLARE_NON_COPYABLE_WITH_LEAK_DETECTOR(Editor)
};

AudioProcessorEditor* Processor::createEditor() { return new Editor(*this); }
} // namespace wave::host

juce::AudioProcessor* JUCE_CALLTYPE createPluginFilter() {
    return new wave::host::Processor();
}
