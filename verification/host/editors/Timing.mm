// Timed code calls only the packaged product. No kernel or generated headers.
#include "Probe.h"
#import <AppKit/AppKit.h>
#import <WebKit/WebKit.h>
#include <dlfcn.h>
#include <mach/mach.h>
#include <mach/mach_time.h>
#include <numeric>
#include <thread>
#include "View.h"
#include "Meters.h"
#include "Trace.h"

namespace wave::probe {
void start();
unsigned finish();

static void checkCounter(const var& job) {
    auto* control = dlopen(job["control"].toString().toRawUTF8(), RTLD_NOW | RTLD_LOCAL);
    if (!control) throw std::runtime_error(dlerror());
    auto probe = reinterpret_cast<void(*)()>(dlsym(control, "exerciseAllocations"));
    require(probe != nullptr, "Missing allocation sentinel");
    start();
    probe();
    require(finish() == 3, "The counter did not observe all allocations in the loaded module");
    dlclose(control);
}

// Seeded stereo noise identifies the source position of a snapshot. Tones
// exercise the gain computer and keep the delay feedback path non-silent.
static Buffer signal(int hz, int length) {
    Buffer audio(2, length);
    uint32_t seed = 57231;
    for (int i = 0; i < length; ++i) {
        const double phase = MathConstants<double>::twoPi * i / hz;
        for (int c = 0; c < 2; ++c) {
            seed = 1664525u * seed + 1013904223u;
            audio.setSample(c, i, float(.25 * std::sin((c ? 661 : 439) * phase)
                + .12 * std::sin((c ? 3311 : 3083) * phase) + double(seed) / 53687091200. - .04));
        }
    }
    return audio;
}

// Retain public frames by reference, then serialize and compare outside the
// timed interval. Never infer packet delivery from peaks or timer counts.
static void history(View& view, const Buffer& dry, const Buffer& wet, int hz, int delay, DynamicObject& r) {
    constexpr int width = 4096;
    const int count = view.eval("waveTiming.audio.length").getIntValue();
    require(count > 1 && count == view.eval("waveTiming.spectra").getIntValue(),
            "Missing onAudio/onSpectrum callback pairs");
    const int n = dry.getNumSamples();
    int last = delay, segment = delay, unique = 0, checked = 0, gaps = 0, longest = 0, discontinuities = 0;
    for (int index = 0; index < count; ++index) {
        const var frame = JSON::parse(view.eval(R"JS((i => {
            const a = waveTiming.audio[i];
            const encode = x => btoa(String.fromCharCode(...new Uint8Array(x.buffer,x.byteOffset,x.byteLength)));
            return JSON.stringify([a.rate,a.discontinuity,...[...a.input,...a.output].map(encode),
                                   a.endFrame,a.validFrames,a.advanceFrames,a.gapFrames]);
        })()JS" + String(index) + ")"));
        require(int(frame[0]) == hz, "Wrong analysis sample rate");
        float lanes[4][width];
        for (int c = 0; c < 4; ++c) {
            MemoryOutputStream bytes(lanes[c], sizeof(lanes[c]));
            require(Base64::convertFromBase64(bytes, frame[c+2].toString()) &&
                    bytes.getDataSize() == sizeof(lanes[c]), "Malformed analysis lane");
        }
        int end = last;
        do {
            require(++end <= n, "Unmatched analysis position");
        } while (dry.getSample(0,end-delay-1) != lanes[0][width-1] ||
                 dry.getSample(1,end-delay-1) != lanes[1][width-1]);
        int pad = 0;
        while (pad < width && lanes[0][pad] == 0 && lanes[1][pad] == 0) ++pad;
        const int begin = end - (width-pad);
        // A new segment sets its flag once. At 48 kHz several following
        // snapshots can still start with zero padding as the window fills.
        if (index && bool(frame[1])) {
            ++discontinuities;
            segment = end - int(frame[6]);
        }
        require(int(frame[6]) == end - segment && int(frame[7]) == end - begin,
                "Public sample clock disagrees with retained audio");
        if (bool(frame[1])) {
            require(frame[8].isVoid() && frame[9].isVoid(), "Unexpected timing across segments");
        } else {
            require(index > 0 && int(frame[8]) == end - last && !frame[9].isVoid()
                    && int(frame[9]) == std::max(0,begin - last), "Incorrect advance or gap");
        }
        require(begin >= delay && begin == std::max(segment,end-width), "Unexpected history padding");
        for (int c = 0; c < 4; ++c) {
            for (int i=0; i<pad; ++i) require(lanes[c][i] == 0, "Wet data without a dry partner");
            auto* ref = c < 2 ? dry.getReadPointer(c,begin-delay) : wet.getReadPointer(c-2,begin);
            require(!memcmp(ref, lanes[c]+pad, (width-pad) * sizeof(float)), "Unpaired or spliced history");
        }
        unique += end - std::max(begin,last);
        checked += width-pad;
        if (begin > last) { ++gaps; longest = std::max(longest,begin-last); }
        last = end;
    }
    r.setProperty("snapshots", count);
    r.setProperty("resets", discontinuities);
    r.setProperty("compared", checked);
    r.setProperty("uncovered", n - delay - unique);
    r.setProperty("gaps", gaps);
    r.setProperty("longest", longest);
    r.setProperty("tail", n-last);
}

static void pace(AudioPluginInstance* effect, Buffer& audio, int hz, bool stall, DynamicObject& r,
                 AudioProcessorParameter* change = nullptr) {
    mach_timebase_info_data_t tb;
    mach_timebase_info(&tb);
    const double tickNs = double(tb.numer) / tb.denom;
    const double period = 1.e9 * block / hz / tickNs;
    const int total = audio.getNumSamples() / block;
    std::vector<uint64_t> ticks(total), starts(total);
    std::atomic<int> progress{0};
    std::atomic<bool> done{false};
    uint64_t threadNs = 0, processNs = 0;
    int held = 0;
    unsigned allocations = 0;
    std::thread worker([&] {
        MidiBuffer midi;
        ScopedNoDenormals flush;
        const auto cpu = clock_gettime_nsec_np(CLOCK_PROCESS_CPUTIME_ID);
        const auto workerCpu = clock_gettime_nsec_np(CLOCK_THREAD_CPUTIME_ID);
        const auto origin = mach_absolute_time();
        for (int i = 0; i < total; ++i) {
            mach_wait_until(origin + uint64_t(i * period));
            Buffer part(audio.getArrayOfWritePointers(), 2, i*block, block);
            start();
            const auto before = mach_absolute_time();
            if (effect) effect->processBlock(part, midi);
            const auto after = mach_absolute_time();
            allocations += finish();
            ticks[i] = after - before;
            starts[i] = before - origin;
            progress.store(i+1);
        }
        mach_wait_until(origin + uint64_t(total*period));
        threadNs = clock_gettime_nsec_np(CLOCK_THREAD_CPUTIME_ID) - workerCpu;
        processNs = clock_gettime_nsec_np(CLOCK_PROCESS_CPUTIME_ID) - cpu;
        done = true;
    });
    while (!done) {
        if (change && progress >= total / 5) {
            change->setValueNotifyingHost(.75f);
            change = nullptr;
        }
        if (stall && !held && progress >= total / 3) {
            const int at = progress;
            std::this_thread::sleep_for(std::chrono::milliseconds(240));
            held = (progress.load() - at) * block;
        }
        pump();
    }
    worker.join();
    require(!stall || held > 32768, "Stall did not exceed queue capacity");
    const auto over = std::count_if(ticks.begin(), ticks.end(), [&](auto t) { return t > period; });
    // Classify the two existing timestamps after the worker stops. The
    // absolute pacing clock does not reset after a missed wake-up.
    int late = 0, startedLate = 0, consecutive = 0, longest = 0;
    uint64_t latest = 0;
    for (int i = 0; i < total; ++i) {
        const auto target = uint64_t(i * period);
        const auto end = uint64_t((i+1) * period);
        const auto finishTick = starts[i] + ticks[i];
        if (finishTick > end) {
            ++late;
            startedLate += starts[i] > end;
            longest = std::max(longest, ++consecutive);
            latest = std::max(latest, finishTick - end);
        } else {
            consecutive = 0;
        }
        starts[i] = starts[i] > target ? starts[i] - target : 0;
    }
    std::sort(starts.begin(),starts.end());
    std::sort(ticks.begin(),ticks.end());
    const auto sum = std::accumulate(ticks.begin(),ticks.end(),uint64_t(0));
    r.setProperty("blocks", total);
    r.setProperty("callback", 100. * sum / (total*period));
    r.setProperty("worker", 100. * threadNs / (total*period*tickNs));
    r.setProperty("host", 100. * processNs / (total*period*tickNs));
    r.setProperty("p99", ticks[(total*99+99)/100-1]*tickNs/1000.);
    r.setProperty("max", ticks.back()*tickNs/1000.);
    r.setProperty("over", int(over));
    r.setProperty("late", late);
    r.setProperty("started_late", startedLate);
    r.setProperty("crossed", late - startedLate);
    r.setProperty("longest_late_streak", longest);
    r.setProperty("max_finish_late_us", latest*tickNs/1000.);
    r.setProperty("p99_start_us", starts[(total*99+99)/100-1]*tickNs/1000.);
    r.setProperty("max_start_us", starts.back()*tickNs/1000.);
    r.setProperty("alloc", int(allocations));
    if (stall) r.setProperty("held", held);
}

#include "Backpressure.h"

void inspectEditor(AudioPluginInstance& plugin, AudioProcessorParameter* param, const var& job,
                   const Buffer&, DynamicObject& result) {
    if (job["trace"]) {
        result.setProperty("trace", inspectTrace(plugin));
        return;
    }
    require(param != nullptr, "Expected the first effect parameter");
    if (job["meters"]) {
        result.setProperty("meters", inspectMeters(plugin, *param));
        return;
    }
    checkCounter(job);
    if (job.hasProperty("pressure")) {
        result.setProperty("pressure", pressure(plugin, *param, job["pressure"].toString()));
        return;
    }
    const int hz = job["sample_rate"];
    const int blocks = int(std::round(double(job["duration"]) * hz / (2*block))) * 2;
    const int delay = job["latency_samples"];
    require((hz == 48000 || hz == 192000) && blocks*block >= hz/2 && blocks*block <= hz*5, "Invalid run");
    const auto dry = signal(hz, blocks*block);
    Buffer reference;
    const auto run = [&](const char* mode, bool opened, bool capture, bool stall) {
        @autoreleasepool {
            plugin.releaseResources();
            plugin.prepareToPlay(hz, block);
            plugin.reset();
            require(plugin.getLatencySamples() == delay, "Unexpected latency");
            param->setValueNotifyingHost(.625f);
            Buffer warm(dry);
            renderRange(plugin, warm, 0, block*128);
            require(std::abs(param->getValue()-.625f)<1e-5, "Control was not applied");
            auto view = opened ? std::make_unique<View>(plugin,capture) : nullptr;
            var row(new DynamicObject());
            auto& r = *row.getDynamicObject();
            Buffer audio(dry);
            pace(&plugin, audio, hz, stall, r);
            if (view) {
                const auto end = Clock::now();
                waitFor([&]{ return elapsed(end) > 105; });
                r.setProperty("stock_spectrum",view->stock);
                r.setProperty("states", view->eval("waveTiming.states").getIntValue());
                if (capture) history(*view, dry, audio, hz, delay, r);
                require(!stall || int(row["resets"]) > 0, "No discontinuity after forced queue overflow");
            }
            if (!reference.getNumSamples()) {
                for (int c = 0; c < 2; ++c) {
                    require(audio.getMagnitude(c,0,dry.getNumSamples()) > .01, "Silent input or output");
                    for (int i=0; i<dry.getNumSamples(); ++i)
                        if (!std::isfinite(audio.getSample(c,i))) throw std::runtime_error("Nonfinite output");
                }
                reference = audio;
            } else for (int c=0; c<2; ++c)
                require(!memcmp(reference.getReadPointer(c), audio.getReadPointer(c),
                                sizeof(float)*dry.getNumSamples()), "Editor changed the measured output");
            result.setProperty(mode,row);
        }
    };
    if (job["floor"]) {
        var floor(new DynamicObject());
        Buffer passthrough(dry);
        pace(nullptr, passthrough, hz, false, *floor.getDynamicObject());
        result.setProperty("floor", floor);
    }
    for (int i=0; i<3; ++i) {
        const auto mode = (i + int(job["rotate"])) % 3;
        run(mode == 0 ? "closed" : mode == 1 ? "stock" : "listeners", mode != 0, mode == 2, false);
    }
    if (job["stress"] && hz==192000) run("stalled",true,true,true);
}
} // namespace wave::probe

int main() {
    @autoreleasepool {
        [[NSApplication sharedApplication] setActivationPolicy:NSApplicationActivationPolicyProhibited];
        return wave::probe::run();
    }
}
