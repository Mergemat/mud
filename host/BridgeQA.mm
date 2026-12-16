// Integration test for the real WKWebView in a compiled product. Never opens
// audio devices, installs a plug-in, or sends synthetic input to another app.
#import <AppKit/AppKit.h>
#import <WebKit/WebKit.h>
#include <juce_audio_processors/juce_audio_processors.h>
#include <chrono>
#include <cmath>
#include <iostream>
#include <stdexcept>
#include <vector>

// WebKit normally suspends requestAnimationFrame in an occluded window.
// Supply a visible drawing context without ordering a real window onscreen.
@interface WaveQAPanel : NSWindow
@end
@implementation WaveQAPanel
- (BOOL)isVisible { return YES; }
- (NSWindowOcclusionState)occlusionState { return NSWindowOcclusionStateVisible; }
@end

namespace wave::probe {
void start();
unsigned finish();
}

namespace {
using namespace juce;
using Clock = std::chrono::steady_clock;

void check(bool ok, const char* message) {
    if (!ok) throw std::runtime_error(message);
}

template <typename Test>
bool spinUntil(Test done, double seconds = 4.0) {
    const auto end = Clock::now() + std::chrono::duration<double>(seconds);
    while (!done()) {
        if (Clock::now() > end) return false;
        @autoreleasepool {
            [[NSRunLoop currentRunLoop] runUntilDate:[NSDate dateWithTimeIntervalSinceNow:0.010]];
        }
    }
    return true;
}

WKWebView* findView(NSView* root) {
    if ([root isKindOfClass:[WKWebView class]]) return static_cast<WKWebView*>(root);
    for (NSView* child in root.subviews)
        if (auto* result = findView(child)) return result;
    return nil;
}

String js(WKWebView* view, const String& source) {
    __block bool done = false;
    __block String result, error;
    [view evaluateJavaScript:[NSString stringWithUTF8String:source.toRawUTF8()]
       completionHandler:^(id value, NSError* e) {
        if (e) error = String::fromUTF8(e.localizedDescription.UTF8String);
        else if (value) result = String::fromUTF8([[value description] UTF8String]);
        done = true;
    }];
    check(spinUntil(^bool { return done; }), "WebKit evaluation timed out");
    if (error.isNotEmpty()) throw std::runtime_error(error.toStdString());
    return result;
}

void snapshot(WKWebView* view, const char* path) {
    __block bool done = false, ok = false;
    auto* destination = [NSString stringWithUTF8String:path];
    [view takeSnapshotWithConfiguration:nil completionHandler:^(NSImage* image, NSError*) {
        if (image) {
            NSBitmapImageRep* bitmap = [NSBitmapImageRep imageRepWithData:image.TIFFRepresentation];
            auto* png = [bitmap representationUsingType:NSBitmapImageFileTypePNG properties:@{}];
            ok = [png writeToFile:destination atomically:YES];
        }
        done = true;
    }];
    check(spinUntil(^bool { return done; }, 10.0) && ok, "Could not save the editor snapshot");
}

struct Recorder final : AudioProcessorParameter::Listener {
    explicit Recorder(RangedAudioParameter& p) : param(p) { param.addListener(this); }
    ~Recorder() override { param.removeListener(this); }
    void parameterValueChanged(int, float) override { ++changes; }
    void parameterGestureChanged(int, bool start) override { start ? ++began : ++ended; }
    RangedAudioParameter& param;
    int began = 0, ended = 0, changes = 0;
};

// Reordering controls in a new release must not silently swap saved values.
// Refuse unrelated and malformed state before trying the reordered document.
void checkState(AudioProcessor& processor) {
    const auto& params = processor.getParameters();
    MemoryBlock saved;
    processor.getStateInformation(saved);
    const auto state = AudioProcessor::getXmlFromBinary(saved.getData(), static_cast<int>(saved.getSize()));
    check(state && state->getNumChildElements() == params.size(), "Missing parameter state");
    XmlElement reordered(*state);
    reordered.deleteAllChildElements();
    for (auto* value : state->getChildWithTagNameIterator("Value"))
        reordered.prependChildElement(new XmlElement(*value));

    const auto read = [&] {
        std::vector<float> values;
        for (auto* parameter : params) values.push_back(parameter->getValue());
        return values;
    };
    const auto restore = [&](const XmlElement& xml) {
        MemoryBlock data;
        AudioProcessor::copyXmlToBinary(xml, data);
        processor.setStateInformation(data.getData(), static_cast<int>(data.getSize()));
    };
    const auto initial = read();
    for (auto* p : params) p->setValueNotifyingHost(p->getValue() < 0.5f ? 1.0f : 0.0f);
    const auto changed = read();
    state->setAttribute("product", 0);
    restore(*state);
    processor.setStateInformation("invalid", 7);
    check(read() == changed, "Foreign or malformed state modified a parameter");
    restore(reordered);
    const auto restored = read();
    for (size_t i = 0; i < initial.size(); ++i)
        check(std::abs(restored[i] - initial[i]) < 1e-5f, "State did not restore by parameter ID");
}

// At 48 kHz, each 512-sample display interval contains both channel peaks
// and a 256-point, 2:1-decimated mono waveform. Verify every displayed value.
bool processAndCompare(AudioProcessor& processor, WKWebView* view) {
    AudioBuffer<float> audio(2, 128);
    MidiBuffer midi;
    float leftPeak = 0, rightPeak = 0;
    std::array<float, 256> expected {};
    for (int block = 0; block < 4; ++block) {
        for (int i = 0; i < 128; ++i) {
            const auto frame = 128 * block + i;
            audio.setSample(0, i, 0.27f * std::sin(frame * 0.041f));
            audio.setSample(1, i, 0.14f * std::cos(frame * 0.03f));
        }
        processor.processBlock(audio, midi);
        for (int i = 0; i < 128; ++i) {
            const auto l = audio.getSample(0, i), r = audio.getSample(1, i);
            leftPeak = std::max(leftPeak, std::abs(l));
            rightPeak = std::max(rightPeak, std::abs(r));
            if (i % 2 == 0) expected[64 * block + i / 2] = 0.5f * l + 0.5f * r;
        }
    }
    // Some processors intentionally output silence for the first interval.
    if (leftPeak == 0 && rightPeak == 0) return false;
    check(spinUntil([&] { return js(view, "!!_waveQA.active") == "1"; }),
          "Live metering never reached the public Wave subscriber");
    const auto state = JSON::parse(js(view, "JSON.stringify(_waveQA.active)"));
    const auto* peaks = state["peak"].getArray();
    const auto* scope = state["scope"].getArray();
    auto near = [](double a, double b) { return std::abs(a - b) <= 1e-6 * std::max(1.0, std::abs(b)); };
    check(peaks && peaks->size() == 2 && near((*peaks)[0], leftPeak) && near((*peaks)[1], rightPeak),
          "Peak mismatch between DSP and WebKit");
    check(scope && scope->size() == 256, "Missing waveform samples");
    for (int i = 0; i < 256; ++i)
        check(near((*scope)[i], expected[i]), "Waveform mismatch between DSP and WebKit");
    return true;
}

// Saturate the bounded UI queue while the message loop is paused, a stress
// case for a stalled editor. Buffer setup and stimulus are outside the probe.
constexpr int probedBlocks = 512;
void checkCallbacks(AudioProcessor& processor) {
    void* (*volatile allocate)(std::size_t) = &::operator new;
    wave::probe::start();
    auto* test = allocate(1);
    ::operator delete(test);
    check(wave::probe::finish() == 1, "Allocation counter self-test failed");
    AudioBuffer<float> audio(2, 128);
    MidiBuffer midi;
    unsigned allocations = 0;
    for (int block = 0; block < probedBlocks; ++block) {
        std::fill_n(audio.getWritePointer(0), 128, block & 1 ? 0.2f : -0.2f);
        std::fill_n(audio.getWritePointer(1), 128, 0.12f);
        wave::probe::start();
        processor.processBlock(audio, midi);
        allocations += wave::probe::finish();
    }
    check(allocations == 0, "The host processBlock performed C++ heap allocations");
}

bool run(AudioProcessor& processor, const char* screenshot) {
    auto& params = processor.getParameters();
    auto* param = params.isEmpty() ? nullptr : dynamic_cast<RangedAudioParameter*>(params[0]);
    const auto initial = param ? param->getValue() : 0.0f;
    const String id = param ? param->getParameterID() : "";
    bool traceTested = false;
    for (int pass = 0; pass < 2; ++pass) {
        std::unique_ptr<AudioProcessorEditor> editor(processor.createEditorAndMakeActive());
        check(editor != nullptr, "Editor creation failed");
        auto* panel = [[[WaveQAPanel alloc]
            initWithContentRect:NSMakeRect(0, 0, editor->getWidth(), editor->getHeight())
            styleMask:NSWindowStyleMaskBorderless backing:NSBackingStoreBuffered defer:NO] autorelease];
        [panel setReleasedWhenClosed:NO];
        editor->addToDesktop(ComponentPeer::windowIsTemporary | ComponentPeer::windowIgnoresKeyPresses
                             | ComponentPeer::windowIgnoresMouseClicks, panel.contentView);
        auto* container = static_cast<NSView*>(editor->getWindowHandle());
        editor->setVisible(true);
        check(spinUntil([&] { return findView(container) != nil; }), "WKWebView was not attached");
        WKWebView* view = findView(container);
        check(spinUntil([&] {
            return !view.loading && [view.URL.scheme isEqualToString:@"juce"]
                && js(view, "typeof window.__JUCE__?.backend === 'object' && document.readyState === 'complete'") == "1";
        }, 12.0), "The embedded document did not finish loading");

        check(js(view, "window.Wave?.native === true") == "1", "Public Wave API did not bind to native host");
        // Subscribe at the transport layer too. This catches missing native
        // bindings independently of any custom metering or view design.
        js(view, R"JS((() => {
            const b = window.__JUCE__.backend;
            window._waveQA = { frames: 0, latest: {}, peak: [], scope: [] };
            Wave.subscribe(s => {
                if (s.peak.length === 2 && s.scope.length === 256) _waveQA.initial = true;
                if (s.peak.some(v => v > 0)) _waveQA.active = {peak:s.peak, scope:s.scope};
            });
            b.addEventListener('waveState', s => {
                ++_waveQA.frames;
                _waveQA.latest = s.values;
                _waveQA.peak = s.peak;
                _waveQA.scope = s.scope;
            });
        })())JS");
        check(spinUntil([&] { return js(view, "!!_waveQA.initial") == "1"; }),
              "No initial state reached a Wave subscriber after loading the editor");
        js(view, "window.__JUCE__.backend.emitEvent('waveEdit',{type:'ready'}); true");
        check(spinUntil([&] { return js(view, "_waveQA.frames > 0") == "1"; }),
              "The browser did not receive waveState");
        check(js(view, "_waveQA.peak.length === 2 && _waveQA.scope.length === 256") == "1",
              "Unexpected visualizer shape");
        if (pass == 0) traceTested = processAndCompare(processor, view);
        if (param != nullptr) {
            Recorder record(*param);
            const auto target = initial > 0.5f ? 0.19f : 0.81f;
            const String actual(param->convertFrom0to1(target), 12);
            const String key = JSON::toString(var(id), true);
            js(view, "Wave.begin(" + key + "); Wave.set(" + key + "," + actual + "); Wave.end(" + key + "); true");
            check(spinUntil([&] { return record.ended == 1; }),
                  "Browser edit did not reach the host");
            check(record.began == 1 && record.changes == 1 && std::abs(param->getValue() - target) < 0.0001f,
                  "The host observed an invalid parameter gesture or value");
            check(spinUntil([&] {
                return std::abs(js(view, "_waveQA.latest[" + key + "]").getDoubleValue() - actual.getDoubleValue())
                       < std::max(0.0001, std::abs(actual.getDoubleValue()) * 0.00001);
            }), "Edited target was never acknowledged in the browser");
            const auto prior = js(view, "_waveQA.frames").getIntValue();
            param->setValueNotifyingHost(initial);
            const auto expected = param->convertFrom0to1(initial);
            check(spinUntil([&] {
                return js(view, "_waveQA.frames").getIntValue() > prior
                    && std::abs(js(view, "Wave.values[" + key + "]").getDoubleValue() - expected)
                       < std::max(0.0001, std::abs(static_cast<double>(expected)) * 0.00001);
            }), "Host automation was not reflected in the browser");
        }
        if (pass == 0 && screenshot) {
            js(view, "window._waveQA.drawn = false; requestAnimationFrame(() => requestAnimationFrame(() => _waveQA.drawn = true)); true");
            check(spinUntil([&] { return js(view, "_waveQA.drawn") == "1"; }), "Editor did not draw");
            snapshot(view, screenshot);
        }
        if (pass == 1) checkCallbacks(processor);
        std::unique_ptr<Recorder> interrupted;
        if (param && pass == 0) {
            interrupted = std::make_unique<Recorder>(*param);
            js(view, "Wave.begin(" + JSON::toString(var(id), true) + "); true");
            check(spinUntil([&] { return interrupted->began == 1; }), "Drag never started");
        }
        editor->setVisible(false);
        processor.editorBeingDeleted(editor.get());
        editor.reset();
        check(!interrupted || interrupted->ended == 1, "Closing the editor left an open host gesture");
    }
    return traceTested;
}
} // namespace

int main(int argc, char** argv) {
    @autoreleasepool {
        [NSApplication sharedApplication];
        [NSApp setActivationPolicy:NSApplicationActivationPolicyAccessory];
        juce::ScopedJuceInitialiser_GUI gui;
        try {
            std::unique_ptr<juce::AudioProcessor> processor(createPluginFilter());
            checkState(*processor);
            processor->prepareToPlay(48000, 128);
            const auto trace = run(*processor, argc > 1 ? argv[1] : nullptr);
            processor->releaseResources();
            std::cout << "{\"ok\":true,\"editor_opens\":2,\"scope_samples\":256,\"parameter_roundtrip\":"
                      << (processor->getParameters().isEmpty() ? "false" : "true")
                      << ",\"state_roundtrip\":true,\"signal_verified\":" << (trace ? "true" : "false")
                      << ",\"probed_blocks\":" << probedBlocks << ",\"cpp_allocations\":0}\n";
        } catch (const std::exception& e) {
            std::cerr << "Wave bridge test failed: " << e.what() << '\n';
            return 1;
        }
    }
    return 0;
}
