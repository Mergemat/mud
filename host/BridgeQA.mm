// Integration test for the real WKWebView in a compiled product. Never opens
// audio devices, installs a plug-in, or sends synthetic input to another app.
#import <AppKit/AppKit.h>
#import <WebKit/WebKit.h>
#include <juce_audio_processors/juce_audio_processors.h>
#include <chrono>
#include <cmath>
#include <iostream>
#include <stdexcept>
#include <thread>
#include <vector>
#include "Scope.hpp"

// WebKit normally suspends requestAnimationFrame in an occluded window.
// Supply a visible drawing context without ordering a real window onscreen.
@interface MUDQAPanel : NSWindow
@end
@implementation MUDQAPanel
- (BOOL)isVisible { return YES; }
- (NSWindowOcclusionState)occlusionState { return NSWindowOcclusionStateVisible; }
@end

namespace mud::probe {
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
    check(spinUntil([&] { return js(view, "!!_mudQA.active") == "1"; }),
          "Live metering never reached the public MUD subscriber");
    const auto state = JSON::parse(js(view, "JSON.stringify(_mudQA.active)"));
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
    mud::probe::start();
    auto* test = allocate(1);
    ::operator delete(test);
    check(mud::probe::finish() == 1, "Allocation counter self-test failed");
    AudioBuffer<float> audio(2, 128);
    MidiBuffer midi;
    unsigned allocations = 0;
    for (int block = 0; block < probedBlocks; ++block) {
        std::fill_n(audio.getWritePointer(0), 128, block & 1 ? 0.2f : -0.2f);
        std::fill_n(audio.getWritePointer(1), 128, 0.12f);
        mud::probe::start();
        processor.processBlock(audio, midi);
        allocations += mud::probe::finish();
    }
    check(allocations == 0, "The host processBlock performed C++ heap allocations");
}

// A bypassed block must return the delayed input. After bypass, compare a
// delayed effect with an uninterrupted second instance, including its overlap.
void checkBypass(AudioProcessor& processor) {
    const int latency = processor.getLatencySamples();
    check(latency >= 0 && latency <= mud::host::maxLatencySamples, "Invalid host latency");
    std::unique_ptr<AudioProcessor> reference(createPluginFilter());
    MemoryBlock state;
    processor.getStateInformation(state);
    reference->setStateInformation(state.getData(), static_cast<int>(state.getSize()));
    reference->prepareToPlay(48000, 128);
    MidiBuffer midi;
    AudioBuffer<float> empty(0, 32), shortBlock(2, 0);
    processor.processBlockBypassed(empty, midi);
    processor.processBlockBypassed(shortBlock, midi);
    auto sample = [](int ch, int frame) {
        if (frame < 0) return 0.0f;
        const int value = (frame * (ch == 0 ? 19 : 43) + ch * 111 + 17) % 4093;
        return static_cast<float>(value - 2046) / 4096.0f;
    };
    for (int channels : { 1, 2 }) {
        processor.reset();
        reference->reset();
        int cursor = 0;
        auto test = [&](bool bypass, int count) {
            AudioBuffer<float> actual(channels, count), wet(channels, count);
            for (int ch = 0; ch < channels; ++ch)
                for (int i = 0; i < count; ++i) {
                    const auto value = sample(ch, cursor + i);
                    actual.setSample(ch, i, value);
                    wet.setSample(ch, i, value);
                }
            if (!bypass || latency > 0) reference->processBlock(wet, midi);
            mud::probe::start();
            if (bypass) processor.processBlockBypassed(actual, midi);
            else processor.processBlock(actual, midi);
            check(mud::probe::finish() == 0, "Allocation during bypass or transition");
            for (int ch = 0; ch < channels; ++ch)
                for (int i = 0; i < count; ++i) {
                    const float value = actual.getSample(ch, i);
                    if (bypass)
                        check(value == sample(ch, cursor + i - latency), "Incorrect bypass delay");
                    else
                        check(std::abs(value - wet.getSample(ch, i)) < 1e-5f,
                              "Bypass transition disturbed the wet timeline");
                }
            cursor += count;
        };
        test(true, 17);                       // Leading silence for a delayed plugin.
        test(false, latency + 37);            // Prime the always-running dry ring.
        test(true, 83);
        test(false, 19);
        test(true, 2 * latency + 127);        // Multiple wraps in one callback.
        test(false, latency + 97);
        processor.reset();
        cursor = 0;
        test(true, latency + 59);             // No stale audio from before reset.
    }
    processor.reset();
    reference->releaseResources();
}

// A rising left channel identifies the last frame in each batch. A falling
// right channel identifies the first. Both values and the rolling trace
// must belong to exactly the same interval, even if a read races a write.
void checkMeter() {
    mud::host::Scope meter;
    mud::host::Scope::Frame frame;
    meter.prepare(24000);
    meter.setActive(true);
    constexpr int total = 131072;
    std::atomic<bool> done {false};
    std::thread producer([&] {
        for (int i = 1; i <= total; ++i) {
            const float left = float(i), right = float(i - total - 1);
            meter.push(&left, &right, 1);
        }
        done.store(true);
    });
    int last = 0;
    bool valid = true;
    const auto read = [&] {
        if (!meter.drain(frame)) return;
        const auto end = int(frame.left);
        valid &= end > last && end <= total && frame.right == float(total - last);
        for (int i = 0; i < 256; ++i) {
            const auto sample = end - 255 + i;
            valid &= frame.samples[i] == (sample <= 0 ? 0.f : float(sample) - 0.5f * (total + 1));
        }
        last = end;
    };
    while (!done.load()) read();
    producer.join();
    read();
    check(valid && last == total, "Meter missed a sample or mixed two intervals");

    const float one = 1, zero = 0;
    meter.push(&one, &one, 1);
    meter.reset();
    check(!meter.drain(frame) && !frame.left && !frame.samples.back(), "Meter retained a reset batch");
    meter.push(&one, &one, 1);
    meter.setActive(false);
    meter.setActive(true);
    meter.push(&zero, &zero, 1);
    check(meter.drain(frame) && !frame.left && !frame.right && !frame.samples.back(),
          "Meter crossed activation boundaries");

    std::array<float, 8192> silent {};
    meter.prepare(48000);
    meter.push(silent.data(), silent.data(), int(silent.size()));
    check(meter.drain(frame) && std::abs(frame.holdMs - 2000.0 * silent.size() / 48000.0) < 1e-6,
          "Meter would clear between large render calls");
    meter.push(&zero, &zero, 1);
    check(meter.drain(frame) && frame.holdMs == 120, "Meter kept the large-block timeout");
    meter.push(&one, &one, 1);
    check(meter.drain(frame) && frame.left == 1 && frame.right == 1 && !frame.samples.back(),
          "Meter missed a final sample between trace points");
}

// Deterministic transport checks independent of the plugin. Test silent wet
// output, a mid-packet rate change, wraps, overflow, cancellation and resumption.
void checkQueue() {
    auto queue = std::make_unique<mud::host::SpectrumQueue>();
    mud::host::SpectrumView<0> view(*queue);
    std::array<float, 256> mono {};
    auto push = [&](int n) {
        mono.fill(0.25f);
        queue->process(mono.data(), nullptr, n, [&] { mono.fill(0); });
    };
    auto exact = [](const std::optional<var>& item, int head) {
        if (!item || !item->isObject() || int((*item)["head"]) != head
            || double((*item)["rate"]) != 96000 || !bool((*item)["discontinuity"])
            || double((*item)["endFrame"]) != head) return false;
        std::array<std::array<float, 4096>, 4> expected {};
        for (int ch = 0; ch < 2; ++ch) std::fill_n(expected[ch].data(), head, 0.25f);
        return (*item)["data"].toString() == Base64::toBase64(expected.data(), sizeof(expected));
    };
    queue->prepare(48000);
    push(256);
    check(!view.poll(0), "Inactive analysis emitted audio");
    view.demand(true, true);
    push(17);
    queue->prepare(96000);
    push(256);
    check(exact(view.poll(1), 256), "Invalid mono or rate change history");
    push(256);
    check(!view.poll(20), "Analysis exceeded 30 Hz");
    auto after = view.poll(35);
    check(after && double((*after)["endFrame"]) == 512 && !bool((*after)["discontinuity"]),
          "Throttled history did not preserve the sample counter");
    for (int i = 0; i < 160; ++i) push(256);
    check(view.poll(69).has_value(), "Full FIFO did not drain");
    push(256);
    check(exact(view.poll(103), 256), "Audio after a dropped segment retained old frames");
    push(33);
    view.demand(false, true);
    push(256);
    check(!view.poll(137), "Unsubscribed history was still sent");
    view.demand(true, false);
    push(256);
    view.show(true);
    push(256);
    check(exact(view.poll(171), 256), "Stale samples leaked into a new subscription");
    const auto stopped = view.poll(300);
    check(stopped && stopped->isVoid() && !view.poll(600), "Idle history did not clear exactly once");

    queue->prepare(192000);
    for (int i = 0; i < 24; ++i) push(256);
    auto firstHigh = view.poll(601);
    check(firstHigh && double((*firstHigh)["endFrame"]) == 4096 && view.intervalMs() == 16,
          "Missing high-rate counter or fast timer");
    push(256);
    auto secondHigh = view.poll(617);
    check(secondHigh && double((*secondHigh)["endFrame"]) == 6400,
          "Overlapping high-rate history did not keep up");
    // One late tick at 192 kHz. Deliver all 5120 frames over two ticks.
    for (int i = 0; i < 20; ++i) push(256);
    auto late = view.poll(643);
    check(late && double((*late)["endFrame"]) == 10496, "High-rate display skipped a recoverable burst");
    auto caughtUp = view.poll(659);
    check(caughtUp && double((*caughtUp)["endFrame"]) == 11520, "High-rate display lost the carried tail");
    for (int i = 0; i < 40; ++i) push(256);
    auto batch = view.poll(712);
    check(batch && double((*batch)["endFrame"]) == 15616, "Lost samples in a large burst");
    for (int i = 0; i < 44; ++i) push(256);
    auto resumed = view.poll(770);
    check(resumed && double((*resumed)["endFrame"]) == 33024, "Long stall did not jump to live");
    queue->prepare(96000);
    // Validate the largest ordinary FFT delay without requiring a particular
    // processor. The right channel mirrors the left for this mono capture.
    view.demand(false, true);
    mud::host::SpectrumView<8192> delayed(*queue);
    delayed.demand(true, true);
    for (int i = 0; i < 32; ++i) push(256);
    check(!delayed.poll(810), "Unmatched latency warmup appeared in the analysis");
    mono.fill(0.75f);
    queue->process(mono.data(), nullptr, 256, [&] { mono.fill(0); });
    check(exact(delayed.poll(844), 256), "The first latency-compensated pair did not match");

    // At 192 kHz the queue can hold back a partial display window. All
    // 64 packets of high-rate warmup must fit before the first full window.
    delayed.demand(false, true);
    constexpr int nominal = 4096, limit = 4 * nominal;
    queue->prepare(192000, limit);
    mud::host::SpectrumView<nominal> spread(*queue);
    spread.demand(true, true);
    int pos = 0;
    auto burst = [&](int packets) {
        std::array<float, 256> l, r;
        while (packets-- > 0) {
            for (int i = 0; i < 256; ++i) {
                l[i] = float(pos + i + 1) / 16384;
                r[i] = -l[i];
            }
            queue->process(l.data(), r.data(), 256, [&] {
                for (int i = 0; i < 256; ++i) {
                    l[i] = float(pos + i + 1 - limit) / 32768;
                    r[i] = -l[i];
                }
            });
            pos += 256;
        }
    };
    auto verify = [&](double now, int end) {
        const auto frame = spread.poll(now);
        check(frame && double((*frame)["endFrame"]) == end && int((*frame)["head"]) == end % 4096
              && bool((*frame)["discontinuity"]) == (end == 4096)
              && double((*frame)["rate"]) == 192000 && spread.intervalMs() == 16,
              "Wrong high-rate history offset after spread warmup");
        std::array<std::array<float, 4096>, 4> expected;
        for (int i = end - 4096; i < end; ++i) {
            const int j = i % 4096;
            expected[0][j] = float(i + 1) / 16384;
            expected[1][j] = -expected[0][j];
            expected[2][j] = expected[0][j] * 0.5f;
            expected[3][j] = -expected[2][j];
        }
        check((*frame)["data"].toString() == Base64::toBase64(expected.data(), sizeof(expected)),
              "Misaligned spread history at 192 kHz");
    };
    burst(limit / 256);
    check(!spread.poll(880), "Unpaired high-rate warmup reached the editor");
    burst(24);
    verify(900, 4096);
    burst(4);
    verify(916, 7168);
}

// Independently mark every sample and rate. Both threads access the real
// bounded queue. Drops are allowed, but an unmarked discontinuity is not.
void checkConcurrentQueue() {
    auto queue = std::make_unique<mud::host::SpectrumQueue>();
    queue->listen(true);
    std::atomic<bool> done { false };
    std::thread producer([&] {
        std::array<float, 523> l {}, r {};
        int frame = 0;
        for (int block = 0; block < 4096; ++block) {
            const float rate = block / 71 % 2 == 0 ? 44100.0f : 96000.0f;
            if (block % 71 == 0) queue->prepare(rate);
            const int n = 1 + (block * 73) % int(l.size());
            for (int i = 0; i < n; ++i) {
                l[i] = static_cast<float>(++frame);
                r[i] = rate;
            }
            queue->process(l.data(), r.data(), n, [&] {
                for (int i = 0; i < n; ++i) {
                    l[i] = -l[i];
                    r[i] = -r[i];
                }
            });
        }
        done.store(true);
    });
    bool valid = true;
    int last = 0;
    std::uint64_t serial = 0;
    const auto consume = [&](const mud::host::SpectrumQueue::Packet& packet) {
        if (packet.segment != serial) {
            serial = packet.segment;
            last = int(packet.channels[0][0]) - 1;
        }
        for (int i = 0; i < mud::host::SpectrumQueue::chunk; ++i) {
            ++last;
            valid = valid && packet.channels[0][i] == last && packet.channels[2][i] == -last
                && packet.channels[1][i] == packet.rate && packet.channels[3][i] == -packet.rate;
        }
    };
    while (!done.load()) {
        queue->drain(consume);
        std::this_thread::yield();
    }
    producer.join();
    queue->drain(consume);
    check(valid && last > 0, "Concurrent history contained a torn packet or unmarked gap");
}

using History = std::array<std::array<float, 4096>, 4>;

// Independent one-bin Hann DFT. The pilot is deliberately opposite in L/R
// to catch any implementation that folds to mono before measuring power.
double pilotDb(const History& history, int first) {
    double power = 0;
    for (int ch = first; ch < first + 2; ++ch) {
        double re = 0, im = 0;
        for (int i = 0; i < 4096; ++i) {
            const auto angle = MathConstants<double>::twoPi * i * 64 / 4096;
            const auto win = std::sin(MathConstants<double>::pi * (i + 0.5) / 4096);
            const auto x = history[ch][i] * win * win;
            re += x * std::cos(angle);
            im -= x * std::sin(angle);
        }
        power += re * re + im * im;
    }
    return std::max(-144.0, 10 * std::log10(power / (2.0 * 1024 * 1024)));
}

int historyRate(const AudioProcessor& processor) {
    return processor.getLatencySamples() >= 4096 ? 192000 : 48000;
}

void checkSpectrum(AudioProcessor& processor, WKWebView* view) {
    // A large spectral stage also exercises a rate change with the
    // editor open. The high-rate bridge publishes one full window per tick.
    const auto rate = historyRate(processor);
    const bool highRate = rate == 192000;
    if (highRate) {
        processor.releaseResources();
        processor.prepareToPlay(rate, 257);
    }
    const int delay = processor.getLatencySamples();
    check(delay >= 0 && delay <= 4 * mud::host::maxLatencySamples, "Invalid reported latency");
    js(view, R"JS((() => {
        const q = _mudQA;
        q.alreadyActive = window[Symbol.for('mud.host')].spectrumActive;
        q.before = q.frames;
        q.stopAudio = MUD.onAudio(frame => {
            if (frame.stopped) q.silentAudio = [...frame.input, ...frame.output]
                .every(a => a.every(x => x === 0));
            else q.audio = frame;
        });
        q.stopSpectrum = MUD.onSpectrum(frame => {
            if (frame.stopped) q.silentSpectrum = frame.input.every(x => x === -144)
                && frame.output.every(x => x === -144) && frame.delta.every(x => x === 0);
            else q.spectrum = frame;
        });
        // The probe deliberately replayed ready. Restore a custom view's prior demand.
        if (q.alreadyActive) window.__JUCE__.backend.emitEvent('mudEdit',{type:'spectrum',value:1});
    })())JS");
    check(spinUntil([&] { return js(view, "_mudQA.frames > _mudQA.before") == "1"; }),
          "No acknowledgement for spectrum subscription");
    const int n = highRate ? delay + 4096 : ((delay + 4096 + 768 + 255) / 256) * 256;
    const int wetStart = n - 4096, dryStart = wetStart - delay;
    History expected {};
    processor.reset();
    MidiBuffer midi;
    // Vary callback sizes across multiple packet and ring boundaries.
    constexpr std::array<int, 6> lengths { 1, 23, 128, 253, 97, 257 };
    for (int base = 0, block = 0; base < n; ++block) {
        const int count = std::min(n - base, lengths[block % lengths.size()]);
        AudioBuffer<float> buffer(2, count);
        for (int i = 0; i < count; ++i) {
            const int k = base + i;
            const auto x = static_cast<float>(0.5 * std::sin(MathConstants<double>::twoPi * k * 64 / 4096));
            const auto y = -x + 0.005f * k / n; // A ramp also distinguishes whole-window shifts.
            buffer.setSample(0, i, x);
            buffer.setSample(1, i, y);
            if (k >= dryStart && k < dryStart + 4096) {
                expected[0][k - dryStart] = x;
                expected[1][k - dryStart] = y;
            }
        }
        processor.processBlock(buffer, midi);
        for (int i = 0; i < count; ++i) {
            const int k = base + i - wetStart;
            if (k >= 0) {
                expected[2][k] = buffer.getSample(0, i);
                expected[3][k] = buffer.getSample(1, i);
            }
        }
        base += count;
    }
    check(spinUntil([&] { return js(view, "!!(_mudQA.audio && _mudQA.spectrum)") == "1"; }),
          "Missing public spectrum or audio history");
    const auto observed = JSON::parse(js(view, R"JS((() => {
        const { audio:a, spectrum:s } = _mudQA;
        const lanes = [...a.input, ...a.output];
        const shape = s.rate === a.rate && s.fftSize === 4096
            && s.binHz === a.rate / 4096 && a.discontinuity && s.discontinuity
            && a.endFrame === s.endFrame && a.validFrames === 4096
            && a.gapFrames === null && s.advanceFrames === null
            && lanes.length === 4 && lanes.every(x => x instanceof Float32Array && x.length === 4096)
            && [s.input,s.output,s.delta].every(x => x instanceof Float32Array
                && x.length === 2049 && x.every(Number.isFinite));
        const encode = x => btoa(String.fromCharCode(...new Uint8Array(x.buffer,x.byteOffset,x.byteLength)));
        return JSON.stringify({shape, rate:a.rate, end:a.endFrame, lanes:lanes.map(encode), input:s.input[64],
                               output:s.output[64], delta:s.delta[64]});
    })())JS"));
    check(bool(observed["shape"]) && int(observed["rate"]) == rate
          && int(observed["end"]) == n - delay, "Unexpected public analysis shape, rate or alignment");
    for (int i = 0; i < 4; ++i)
        check(observed["lanes"][i].toString() == Base64::toBase64(expected[i].data(), sizeof(expected[i])),
              "WebKit audio history differs from the latency-aligned native samples");
    const auto dry = pilotDb(expected, 0), wet = pilotDb(expected, 2);
    check(std::abs(double(observed["input"]) - dry) < 0.001
          && std::abs(double(observed["output"]) - wet) < 0.001
          && std::abs(double(observed["delta"]) - (wet - dry)) < 0.001,
          "Unexpected stereo spectrum level at bin 64");
    check(spinUntil([&] { return js(view, "!!(_mudQA.silentAudio && _mudQA.silentSpectrum)") == "1"; }),
          "Idle transport did not send a cleared analysis");
    // Exercise all active capture paths with the consumer stalled.
    checkCallbacks(processor);
    check(js(view, "_mudQA.stopSpectrum(); window[Symbol.for('mud.host')].spectrumActive") == "1",
          "Removing one subscriber disabled the other");
    check(js(view, "_mudQA.stopAudio(); window[Symbol.for('mud.host')].spectrumActive === _mudQA.alreadyActive") == "1",
          "Analysis subscriptions did not return to their original state");
}

bool run(AudioProcessor& processor, const char* screenshot) {
    auto& params = processor.getParameters();
    auto* param = params.isEmpty() ? nullptr : dynamic_cast<RangedAudioParameter*>(params[0]);
    const auto initial = param ? param->getValue() : 0.0f;
    const String id = param ? param->getParameterID() : "";
    // Prime latency while display capture is still inactive. The first
    // measured scope interval then contains real output even for long FFTs.
    MidiBuffer midi;
    for (int i = 0; i < processor.getLatencySamples(); i += 128) {
        AudioBuffer<float> audio(2, std::min(128, processor.getLatencySamples() - i));
        for (int j = 0; j < audio.getNumSamples(); ++j) {
            audio.setSample(0, j, 0.27f * std::sin((i + j) * 0.041f));
            audio.setSample(1, j, 0.14f * std::cos((i + j) * 0.03f));
        }
        processor.processBlock(audio, midi);
    }
    bool traceTested = false;
    for (int pass = 0; pass < 2; ++pass) {
        std::unique_ptr<AudioProcessorEditor> editor(processor.createEditorAndMakeActive());
        check(editor != nullptr, "Editor creation failed");
        auto* panel = [[[MUDQAPanel alloc]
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

        check(js(view, "window.MUD?.native === true") == "1", "Public MUD API did not bind to native host");
        check(js(view, R"JS((() => {
            const host = Object.getOwnPropertyDescriptor(window, Symbol.for('mud.host'));
            return !('receive' in MUD) && !('spectrumActive' in MUD)
                && host?.enumerable === false && typeof host.value.receive === 'function'
                && typeof host.value.spectrumActive === 'boolean';
        })())JS") == "1", "Host transport leaked onto the MUD author API or was missing");
        // Subscribe at the transport layer too. This catches missing native
        // bindings independently of any custom metering or view design.
        js(view, R"JS((() => {
            const b = window.__JUCE__.backend;
            window._mudQA = { frames: 0, latest: {}, peak: [], scope: [] };
            MUD.subscribe(s => {
                if (s.peak.length === 2 && s.scope.length === 256) _mudQA.initial = true;
                if (s.peak.some(v => v > 0)) _mudQA.active = {peak:s.peak, scope:s.scope};
            });
            b.addEventListener('mudState', s => {
                ++_mudQA.frames;
                _mudQA.latest = s.values;
                _mudQA.peak = s.peak;
                _mudQA.scope = s.scope;
            });
        })())JS");
        check(spinUntil([&] { return js(view, "!!_mudQA.initial") == "1"; }),
              "No initial state reached a MUD subscriber after loading the editor");
        js(view, R"JS((() => {
            const b = window.__JUCE__.backend;
            b.emitEvent('mudEdit', {type:'ready'});
            if (window[Symbol.for('mud.host')].spectrumActive) b.emitEvent('mudEdit', {type:'spectrum', value:1});
        })())JS");
        check(spinUntil([&] { return js(view, "_mudQA.frames > 0") == "1"; }),
              "The browser did not receive mudState");
        check(js(view, "_mudQA.peak.length === 2 && _mudQA.scope.length === 256") == "1",
              "Unexpected visualizer shape");
        if (pass == 0) traceTested = processAndCompare(processor, view);
        if (param != nullptr) {
            Recorder record(*param);
            const auto target = initial > 0.5f ? 0.19f : 0.81f;
            const String actual(param->convertFrom0to1(target), 12);
            const String key = JSON::toString(var(id), true);
            js(view, "MUD.begin(" + key + "); MUD.set(" + key + "," + actual + "); MUD.end(" + key + "); true");
            check(spinUntil([&] { return record.ended == 1; }),
                  "Browser edit did not reach the host");
            check(record.began == 1 && record.changes == 1 && std::abs(param->getValue() - target) < 0.0001f,
                  "The host observed an invalid parameter gesture or value");
            check(spinUntil([&] {
                return std::abs(js(view, "_mudQA.latest[" + key + "]").getDoubleValue() - actual.getDoubleValue())
                       < std::max(0.0001, std::abs(actual.getDoubleValue()) * 0.00001);
            }), "Edited target was never acknowledged in the browser");
            const auto prior = js(view, "_mudQA.frames").getIntValue();
            param->setValueNotifyingHost(initial);
            const auto expected = param->convertFrom0to1(initial);
            check(spinUntil([&] {
                return js(view, "_mudQA.frames").getIntValue() > prior
                    && std::abs(js(view, "MUD.values[" + key + "]").getDoubleValue() - expected)
                       < std::max(0.0001, std::abs(static_cast<double>(expected)) * 0.00001);
            }), "Host automation was not reflected in the browser");
        }
        if (pass == 0 && screenshot) {
            js(view, "window._mudQA.drawn = false; requestAnimationFrame(() => requestAnimationFrame(() => _mudQA.drawn = true)); true");
            check(spinUntil([&] { return js(view, "_mudQA.drawn") == "1"; }), "Editor did not draw");
            snapshot(view, screenshot);
        }
        if (pass == 1) checkSpectrum(processor, view);
        std::unique_ptr<Recorder> interrupted;
        if (param && pass == 0) {
            interrupted = std::make_unique<Recorder>(*param);
            js(view, "MUD.begin(" + JSON::toString(var(id), true) + "); true");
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
            checkMeter();
            checkQueue();
            checkConcurrentQueue();
            processor->prepareToPlay(48000, 128);
            const int nominalLatency = processor->getLatencySamples();
            checkBypass(*processor);
            const auto trace = run(*processor, argc > 1 ? argv[1] : nullptr);
            processor->releaseResources();
            std::cout << "{\"ok\":true,\"editor_opens\":2,\"scope_samples\":256,\"parameter_roundtrip\":"
                      << (processor->getParameters().isEmpty() ? "false" : "true")
                      << ",\"state_roundtrip\":true,\"signal_verified\":" << (trace ? "true" : "false")
                      << ",\"spectrum_verified\":true,\"history_frames\":4096,\"queue_verified\":true"
                      << ",\"history_rate\":" << historyRate(*processor)
                      << ",\"bypass_verified\":true,\"latency_samples\":" << nominalLatency
                      << ",\"probed_blocks\":" << probedBlocks << ",\"cpp_allocations\":0}\n";
        } catch (const std::exception& e) {
            std::cerr << "MUD bridge test failed: " << e.what() << '\n';
            return 1;
        }
    }
    return 0;
}
