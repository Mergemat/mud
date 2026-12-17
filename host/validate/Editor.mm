// Exercise the packaged WKWebView through the same public API as an author.
// The host never needs the generated source, a desktop event or an audio device.
#include "Probe.h"
#import <AppKit/AppKit.h>
#import <WebKit/WebKit.h>

// Offline host shell. Never ordered onto a screen, never key, never active.
// Visibility is reported to WebKit only for the embedded drawing surface.
@interface WaveProbePanel : NSWindow
@end
@implementation WaveProbePanel
- (BOOL)isVisible { return YES; }
- (BOOL)canBecomeKeyWindow { return NO; }
- (BOOL)canBecomeMainWindow { return NO; }
- (NSWindowOcclusionState)occlusionState { return NSWindowOcclusionStateVisible; }
@end

namespace wave::probe {
template<typename Test>
void until(Test done, const String& what, double seconds = 3.0) {
    const auto started = Clock::now();
    while (!done()) {
        if (elapsed(started) > seconds * 1000.0) throw std::runtime_error(what.toStdString());
        @autoreleasepool {
            [[NSRunLoop currentRunLoop] runUntilDate:[NSDate dateWithTimeIntervalSinceNow:0.005]];
        }
    }
}

WKWebView* findView(NSView* root) {
    if ([root isKindOfClass:[WKWebView class]]) return static_cast<WKWebView*>(root);
    for (NSView* child in root.subviews)
        if (auto* view = findView(child)) return view;
    return nil;
}

String evaluate(WKWebView* view, const String& source) {
    __block String value, error;
    __block bool done = false;
    [view evaluateJavaScript:[NSString stringWithUTF8String:source.toRawUTF8()]
      completionHandler:^(id result, NSError* problem) {
        if (problem) {
            NSString* details = problem.userInfo[@"WKJavaScriptExceptionMessage"];
            error = String::fromUTF8((details ?: problem.localizedDescription).UTF8String);
        }
        else if (result) value = String::fromUTF8([[result description] UTF8String]);
        done = true;
    }];
    until(^bool { return done; }, "Editor JavaScript did not finish");
    require(error.isEmpty(), "WebKit error: " + error);
    return value;
}

String json(const var& v) { return JSON::toString(v, true, 17); }

struct Inspector {
    Inspector(AudioPluginInstance& owner, const var& job) : instance(owner) {
        require(instance.hasEditor(), "The packaged product has no editor");
        editor.reset(instance.createEditorAndMakeActive());
        require(editor != nullptr, "The packaged editor could not be created");
        panel = [[[WaveProbePanel alloc] initWithContentRect:NSMakeRect(0, 0, 900, 560)
            styleMask:NSWindowStyleMaskBorderless backing:NSBackingStoreBuffered defer:NO] autorelease];
        [panel setReleasedWhenClosed:NO];
        editor->addToDesktop(ComponentPeer::windowIsTemporary | ComponentPeer::windowIgnoresKeyPresses
                             | ComponentPeer::windowIgnoresMouseClicks, panel.contentView);
        editor->setVisible(true);
        until([&] { view = findView(panel.contentView); return view != nil; }, "No WKWebView in the packaged editor");
        __block bool suspended = false;
        [view setAllMediaPlaybackSuspended:YES completionHandler:^{ suspended = true; }];
        until(^bool { return suspended; }, "Could not suspend editor media");
        until([&] {
            return !view.loading && eval("document.readyState === 'complete' && window.Wave?.native === true") == "1";
        }, "No public native Wave API in packaged editor", 8.0);
        require(!panel.keyWindow && !panel.mainWindow, "Unexpected interactive editor window");
        watch(job);
    }
    ~Inspector() {
        if (editor) {
            editor->setVisible(false);
            instance.editorBeingDeleted(editor.get());
            editor.reset();
        }
    }
    String eval(const String& source) { return evaluate(view, source); }
    void watch(const var& job) {
        const auto model = JSON::parse(eval("JSON.stringify({name: Wave.name, params: Wave.params.map(p => p.id)})"));
        auto* ids = model["params"].getArray();
        auto* params = job["params"].getArray();
        require(model["name"] == job["name"] && ids && params && ids->size() == params->size(),
                "Unexpected packaged editor identity or parameter count");
        for (int i = 0; i < ids->size(); ++i)
            require((*ids)[i] == (*params)[i]["id"], "Unexpected editor parameter ID");
        eval(R"JS((() => {
            const q = window.__waveProductQA = { audioCount:0, spectrumCount:0 };
            q.off = Wave.subscribe(({values,scope,peak,tempo}) => {
                q.values = { ...values };
                q.scope = scope;
                q.peak = peak;
                q.tempo = tempo;
            });
            q.offAudio = Wave.onAudio(frame => {
                if (!frame.stopped) { q.audio = frame; q.audioCount++; }
            });
            q.offSpectrum = Wave.onSpectrum(frame => {
                if (!frame.stopped) { q.spectrum = frame; q.spectrumCount++; }
            });
            return true;
        })())JS");
        until([&] { return eval("__waveProductQA.scope.length === 256 && __waveProductQA.peak.length === 2") == "1"; },
            "No initial subscription values in packaged editor");
    }
    // Each synthetic burst produces one fresh pair. Drain it before the next
    // burst so a late frame cannot be mistaken for the final display.
    void waitForAnalysis() {
        const auto next = String(++received);
        until([&] {
            return eval("__waveProductQA.audioCount >= " + next +
                        " && __waveProductQA.spectrumCount >= " + next) == "1";
        }, "Missing onAudio/onSpectrum callback pair " + next);
    }
    void waitValues(const String& key, double target, double range) {
        until([&] {
            const auto source = "Math.abs(__waveProductQA.values[" + key + "] - (" + json(target) + ")) < "
                                + json(std::max(1e-10, range * 3e-5));
            return eval(source) == "1";
        }, "Host automation was not reflected in Wave.values");
    }
    void closeSubscriptions() {
        eval("__waveProductQA.offAudio(); __waveProductQA.offSpectrum(); __waveProductQA.off(); true");
    }
    AudioPluginInstance& instance;
    int received = 0;
    std::unique_ptr<AudioProcessorEditor> editor;
    WaveProbePanel* panel = nil;
    WKWebView* view = nil;
};

struct Gestures final : AudioProcessorParameter::Listener {
    explicit Gestures(AudioProcessorParameter* p) : param(p) { if (param) param->addListener(this); }
    ~Gestures() override { if (param) param->removeListener(this); }
    void parameterValueChanged(int, float v) override { value = v; ++changes; }
    void parameterGestureChanged(int, bool start) override { start ? ++started : ++ended; }
    AudioProcessorParameter* param = nullptr;
    std::atomic<int> changes{0}, started{0}, ended{0};
    std::atomic<float> value{-1};
};

using Stereo = std::array<const float*, 2>;
double spectrumBin(Stereo channels, int bin) {
    double power = 0;
    for (auto* channel : channels) {
        double re = 0, im = 0;
        for (int i = 0; i < 4096; ++i) {
            const auto phase = MathConstants<double>::twoPi * i * bin / 4096;
            const auto win = std::sin(MathConstants<double>::pi * (i + 0.5) / 4096);
            const auto x = channel[i] * win * win;
            re += x * std::cos(phase);
            im -= x * std::sin(phase);
        }
        power += re * re + im * im;
    }
    return std::max(-144., 10 * std::log10(power / (2 * 1024. * 1024.)));
}

void verifyHistory(Inspector& ui, const Buffer& dry, const Buffer& wet, int offset, int latency,
                   DynamicObject& report) {
    const auto data = JSON::parse(ui.eval(R"JS((() => {
        const q = __waveProductQA, a = q.audio, s = q.spectrum;
        const lanes = [...a.input, ...a.output];
        const shape = a.rate === 48000 && s.rate === a.rate && s.fftSize === 4096 &&
            s.binHz === a.rate / 4096 && lanes.length === 4 &&
            lanes.every(x => x instanceof Float32Array && x.length === 4096 && x.every(Number.isFinite)) &&
            [s.input, s.output, s.delta].every(x => x instanceof Float32Array &&
                x.length === 2049 && x.every(Number.isFinite));
        const encode = x => btoa(String.fromCharCode(...new Uint8Array(x.buffer,x.byteOffset,x.byteLength)));
        const bins = [64,1365,1536].map(k => [s.input[k],s.output[k],s.delta[k]]);
        return JSON.stringify({shape, lanes:lanes.map(encode), bins, audio:q.audioCount, spectrum:q.spectrumCount});
    })())JS"));
    require(bool(data["shape"]), "Invalid onAudio or onSpectrum shape");
    const int start = offset - 4096;
    const Stereo input {dry.getReadPointer(0, start - latency), dry.getReadPointer(1, start - latency)};
    const Stereo output {wet.getReadPointer(0, start), wet.getReadPointer(1, start)};
    for (int lane = 0; lane < 4; ++lane) {
        auto* expected = lane < 2 ? input[lane] : output[lane - 2];
        require(data["lanes"][lane] == Base64::toBase64(expected, sizeof(float) * 4096),
                "Packaged onAudio mismatch at lane " + String(lane));
    }
    int idx = 0;
    double peakDb = 0.;
    for (int bin : {64, 1365, 1536}) {
        const auto dbIn = spectrumBin(input, bin), dbOut = spectrumBin(output, bin);
        const auto values = data["bins"][idx++];
        const double diff = std::max({std::abs(double(values[0]) - dbIn), std::abs(double(values[1]) - dbOut),
                                     std::abs(double(values[2]) - (dbOut - dbIn))});
        require(diff < 0.001, "Spectrum mismatch at bin " + String(bin) + " by " + String(diff,6) + " dB");
        peakDb = std::max(peakDb, diff);
    }
    report.setProperty("audio_frames", 4096);
    report.setProperty("audio_channels", 4);
    report.setProperty("spectrum_bins", 3);
    report.setProperty("spectrum_max_db", peakDb);
    report.setProperty("audio_callbacks", data["audio"]);
    report.setProperty("spectrum_callbacks", data["spectrum"]);
}

void inspectEditor(AudioPluginInstance& effect, AudioProcessorParameter* param,
                   const var& job, const Buffer& dry, DynamicObject& result) {
    const auto started = Clock::now();
    var editorReport(new DynamicObject());
    auto& report = *editorReport.getDynamicObject();
    auto reference = readWav(job["editor_reference"].toString());
    const int latency = job["latency_samples"];
    const bool has = param != nullptr;
    const auto control = has ? job["params"][0] : var();
    const auto id = control["id"].toString();
    const auto key = json(id);
    const double lo = control["min"], hi = control["max"];
    const bool toHigh = has && static_cast<float>(control["default"]) < (lo + hi) / 2;
    const float hostTarget = toHigh ? 1.f : 0.f, editTarget = 1.f - hostTarget;
    const double hostValue = toHigh ? hi : lo, editValue = toHigh ? lo : hi;
    MemoryBlock saved;
    @autoreleasepool {
        Inspector ui(effect, job);
        report.setProperty("open_ms", elapsed(started));
        report.setProperty("parameter", has ? var(id) : var{});
        Buffer actual(dry);
        renderRange(effect, actual, 0, 8192);
        until([&] {
            return ui.eval("__waveProductQA.tempo.hasTempo && Math.abs(__waveProductQA.tempo.bpm - "
                + json(job["bpm"]) + ") < 0.001") == "1";
        }, "No host tempo received in packaged editor");
        report.setProperty("tempo", true);
        // No aligned pair exists until the full analysis delay is filled.
        if (latency < 8192) ui.waitForAnalysis();
        if (has) {
            param->beginChangeGesture();
            param->setValueNotifyingHost(hostTarget);
            param->endChangeGesture();
        }
        renderRange(effect, actual, 8192, 16384);
        if (has) ui.waitValues(key, hostValue, hi - lo);
        report.setProperty("host_to_editor", has ? var(true) : var{});
        ui.waitForAnalysis();
        if (has) {
            Gestures observer(param);
            ui.eval("Wave.begin(" + key + "); Wave.set(" + key + "," + json(editValue) + "); Wave.end(" + key + "); true");
            until([&] {
                return observer.started == 1 && observer.ended == 1 && observer.changes > 0 &&
                       std::abs(observer.value.load() - editTarget) < 2e-5f &&
                       std::abs(param->getValue() - editTarget) < 2e-5f;
            }, "Public browser edit did not complete a host gesture");
            report.setProperty("began", observer.started.load());
            report.setProperty("ended", observer.ended.load());
            report.setProperty("changes", observer.changes.load());
        }
        report.setProperty("editor_to_host", has ? var(true) : var{});
        renderRange(effect, actual, 16384, frames);
        Error automation(actual, reference, false);
        report.setProperty("automation_max_abs", automation.peak);
        report.setProperty("automation_rms", automation.rms);
        ui.waitForAnalysis();
        // Only complete 256-frame packets reach the display.
        verifyHistory(ui, dry, actual, frames - frames % 256, latency, report);
        checkBypass(effect, true, true);
        Buffer bypass(dry);
        renderRange(effect, bypass, 0, 16384);
        checkBypass(effect, true, false);
        for (int ch = 0; ch < 2; ++ch)
            for (int i = 0; i < 16384; ++i)
                require(bypass.getSample(ch, i) == dry.getSample(ch, (frames + i - latency) % frames),
                        "Warm bypass differs from latency-aligned input");
        ui.waitForAnalysis();
        require(ui.eval(R"JS((() => {
            const {input,output}=__waveProductQA.audio;
            return input.every((samples,ch) => samples.every((x,i)=>x===output[ch][i]));
        })())JS") == "1", "Bypass analysis is misaligned");
        checkBypass(effect, false, true);
        report.setProperty("bypass", true);
        // A second edit exercises the public batch API and persists a private
        // library value through real host serialization, independently of JS.
        if (has) {
            ui.eval("Wave.apply(Object.fromEntries("
                    "Wave.params.map((p,i)=>[p.id,i?p.max:" + json(hostValue) + "])),"
                    "{session:{'wave.probe':{step:17}}}); true");
            until([&] { return std::abs(param->getValue()-hostTarget)<2e-5f; },
                  "Batch was not delivered to the processor");
            effect.getStateInformation(saved);
            ui.eval("Wave.session.set('wave.probe',null); Wave.apply({[" + key + "]:" + json(editValue) + "}); true");
            until([&] { return std::abs(param->getValue()-editTarget)<2e-5f; }, "Second batch failed");
            effect.setStateInformation(saved.getData(), static_cast<int>(saved.getSize()));
            ui.waitValues(key, hostValue, hi - lo);
            until([&] { return ui.eval("Wave.session.get('wave.probe')?.step") == "17"; },
                  "Session was not restored with the host state");
            report.setProperty("transactions",true);
        }
        ui.closeSubscriptions();
    }
    @autoreleasepool {
        Inspector reopened(effect, job);
        if (has) {
            reopened.waitValues(key, hostValue, hi - lo);
            require(reopened.eval("Wave.session.get('wave.probe')?.step") == "17",
                    "Session missing after editor reopen");
        }
        reopened.closeSubscriptions();
    }
    report.setProperty("reopened", true);
    report.setProperty("elapsed_ms", elapsed(started));
    report.setProperty("ok", true);
    result.setProperty("editor", editorReport);
}
} // namespace wave::probe

int main() {
    @autoreleasepool {
        [[NSApplication sharedApplication] setActivationPolicy:NSApplicationActivationPolicyProhibited];
        return wave::probe::run();
    }
}
