#pragma once
#include "Scope.hpp"
#include "ShaderData.hpp"
#if JUCE_MAC
 #include <Accelerate/Accelerate.h>
#endif
#include <memory>

namespace mud::host {

struct AnalysisLevels {
    static constexpr float floorDb = -144;
    float peak = floorDb, peakL = floorDb, peakR = floorDb;
    float rms = floorDb, rmsL = floorDb, rmsR = floorDb;
    float correlation = 0, monoLoss = 0, peakHz = 0;
    bool hasCorrelation = false, monoNull = false;
};

struct AnalysisFrame {
    static constexpr int size = AnalysisHistory<0>::size, bins = size / 2 + 1;
    static constexpr int columns = 180, rows = 256;
    using Spectrum = std::array<float, bins>;
    using Column = std::array<float, rows>;
    AnalysisHistory<0>::Samples samples {};
    AnalysisLevels inputLevels, outputLevels;
    Spectrum input, output, delta;
    double rate = 0;
    std::uint64_t endFrame = 0, historyRevision = 0, streamRevision = 0;
    int validFrames = 0;
    bool live = false, discontinuity = true;

    AnalysisFrame() noexcept { clear(); }

    // Each mailbox slot remembers its own waterfall revision. Only copy
    // columns appended since this particular slot last belonged to the worker.
    void publishFrom(const AnalysisFrame& src, unsigned plot, bool scroll, bool waveform) noexcept {
        if (waveform) samples=src.samples;
        if (plot & shader::Input) input=src.input;
        if (plot & shader::Output) output=src.output;
        if (plot & shader::Delta) delta=src.delta;
        if (scroll) {
            const auto count = streamRevision == src.streamRevision ?
                std::min<std::uint64_t>(columns, src.historyRevision-historyRevision) : columns;
            for (int i=1; i<=int(count); ++i) {
                const int column=(columns+src.head-i)%columns;
                waterfall[column]=src.waterfall[column];
            }
        }
        head=src.head;
        inputLevels=src.inputLevels; outputLevels=src.outputLevels;
        rate=src.rate; endFrame=src.endFrame; validFrames=src.validFrames;
        live=src.live; discontinuity=src.discontinuity;
        historyRevision=src.historyRevision; streamRevision=src.streamRevision;
    }

    float history(int x, int y) const noexcept {
        if (x < 0 || x >= columns || y < 0 || y >= rows) return AnalysisLevels::floorDb;
        return waterfall[(head + x) % columns][y];
    }
    int historyRow(double hz) const noexcept {
        if (!(hz > 0 && rate > 0 && hz <= rate * 0.5)) return -1;
        return row(hz * size / rate);
    }
    float historyHz(int x, double hz) const noexcept { return history(x, historyRow(hz)); }

private:
    template <int> friend class AnalysisStream;
    std::array<Column, columns> waterfall;
    int head = 0;

    static int row(double bin) noexcept {
        return int(std::round(std::log2(std::max(bin, 1.0)) * (rows - 1) / std::log2(size / 2)));
    }
    void clear() noexcept {
        for (auto& lane : samples) lane.fill(0);
        inputLevels = outputLevels = {};
        input.fill(AnalysisLevels::floorDb);
        output.fill(AnalysisLevels::floorDb);
        delta.fill(0);
        for (auto& col : waterfall) col.fill(AnalysisLevels::floorDb);
        head = validFrames = 0;
        endFrame = 0;
        live = false;
        discontinuity = true;
        ++historyRevision;
        ++streamRevision;
    }
};

namespace analysis {

inline float db(double power) noexcept {
    return power > 0 ? std::max(AnalysisLevels::floorDb, float(10 * std::log10(power)))
                     : AnalysisLevels::floorDb;
}

// Only the aligned suffix contributes to level readings during startup.
// Center in a second pass to retain correlation at large DC offsets.
inline AnalysisLevels levels(const float* left, const float* right, int count) noexcept {
    AnalysisLevels m;
    if (!count) return m;
    double l = 0, r = 0, ll = 0, rr = 0, mid = 0, peakL = 0, peakR = 0;
    for (int i = 0; i < count; ++i) {
        const double x = left[i], y = right[i];
        l += x;
        r += y;
        ll += x * x;
        rr += y * y;
        mid += (x + y) * (x + y) * 0.25;
        peakL = std::max(peakL, std::abs(x));
        peakR = std::max(peakR, std::abs(y));
    }
    const double energy = (ll + rr) * 0.5;
    m.peakL = db(peakL * peakL);
    m.peakR = db(peakR * peakR);
    m.peak = std::max(m.peakL, m.peakR);
    m.rmsL = db(ll / count);
    m.rmsR = db(rr / count);
    m.rms = db(energy / count);
    m.monoNull = energy > 0 && mid == 0;
    if (energy > 0) m.monoLoss = std::max(0.f, -db(mid / energy));
    l /= count;
    r /= count;
    double xx = 0, yy = 0, xy = 0;
    for (int i = 0; i < count; ++i) {
        const double x = left[i] - l, y = right[i] - r;
        xx += x * x;
        yy += y * y;
        xy += x * y;
    }
    m.hasCorrelation = xx > 0 && yy > 0;
    if (m.hasCorrelation) m.correlation = float(std::clamp(xy / std::sqrt(xx * yy), -1., 1.));
    return m;
}

// One complex transform per stereo pair. The sum of the mirrored powers
// cancels the cross term, including for equal and opposite channels.
class Transform final {
    static constexpr int order = 12, size = 1 << order;
    static_assert(size == AnalysisFrame::size);
    std::array<double, size> re, im, window;
   #if JUCE_MAC
    FFTSetupD setup = vDSP_create_fftsetupD(order, kFFTRadix2);
   #else
    std::array<double, size / 2> realRoot, imagRoot;

    // Forward, unnormalised radix-2 transform on the editor thread. Keep
    // the same packed stereo input and power calculation as Accelerate.
    void forward() noexcept {
        for (int i = 1, j = 0; i < size; ++i) {
            int bit = size / 2;
            while (j & bit) { j ^= bit; bit >>= 1; }
            j ^= bit;
            if (i < j) {
                std::swap(re[i], re[j]);
                std::swap(im[i], im[j]);
            }
        }
        for (int span = 2; span <= size; span *= 2) {
            const int half = span / 2, step = size / span;
            for (int base = 0; base < size; base += span) {
                for (int j = 0; j < half; ++j) {
                    const int a = base + j, b = a + half, k = j * step;
                    const double x = re[b] * realRoot[k] - im[b] * imagRoot[k];
                    const double y = im[b] * realRoot[k] + re[b] * imagRoot[k];
                    re[b] = re[a] - x;
                    im[b] = im[a] - y;
                    re[a] += x;
                    im[a] += y;
                }
            }
        }
    }
   #endif
public:
    Transform() noexcept {
       #if !JUCE_MAC
        for (int i = 0; i < size / 2; ++i) {
            const double angle = -6.28318530717958647692 * i / size;
            realRoot[i] = std::cos(angle);
            imagRoot[i] = std::sin(angle);
        }
       #endif
        for (int i = 0; i < size; ++i) {
            const double w = std::sin(3.14159265358979323846 * (i + 0.5) / size);
            window[i] = w * w;
        }
    }
   #if JUCE_MAC
    ~Transform() { if (setup) vDSP_destroy_fftsetupD(setup); }
   #endif
    Transform(const Transform&) = delete;
    Transform& operator=(const Transform&) = delete;

    float measure(const AnalysisHistory<0>::Samples& samples, int head, int lane,
                  double rate, AnalysisFrame::Spectrum& output) noexcept {
       #if JUCE_MAC
        if (!setup) {
            output.fill(AnalysisLevels::floorDb);
            return 0;
        }
       #endif
        for (int i = 0; i < size; ++i) {
            const int j = (head + i) & (size - 1);
            re[i] = samples[lane][j] * window[i];
            im[i] = samples[lane + 1][j] * window[i];
        }
       #if JUCE_MAC
        DSPDoubleSplitComplex data { re.data(), im.data() };
        vDSP_fft_zipD(setup, &data, 1, order, FFT_FORWARD);
       #else
        forward();
       #endif
        int peak = 0;
        for (int i = 0; i <= size / 2; ++i) {
            const int j = (size - i) & (size - 1);
            const double energy = re[i] * re[i] + im[i] * im[i] + re[j] * re[j] + im[j] * im[j];
            const int norm = i == 0 || i == size / 2 ? size : size / 2;
            output[i] = db(energy / (norm * norm));
            if (output[i] > output[peak]) peak = i;
        }
        // A pure Nyquist tone ties its adjacent Hann lobe after the
        // one-sided correction. Prefer the endpoint in that case.
        if (peak == size / 2 - 1 && output.back() == output[peak]) ++peak;
        return float(peak * rate / size);
    }
};

} // namespace analysis

// Single consumer. Also usable with an injected clock for offline tests.
template <int Delay>
class AnalysisStream final {
public:
    AnalysisStream() noexcept {
        const double step = std::log2(result.size / 2) / (result.rows - 1);
        for (int i = 0; i < result.rows; ++i) {
            edges[i] = std::min(result.bins - 1, int(std::exp2(step * (i + 0.5))));
            nearest[i] = int(std::round(std::exp2(step * i)));
        }
    }

    void configure(unsigned spectrum, bool waterfall, bool waveform = true) {
        samples = waveform;
        plot = spectrum;
        scroll = waterfall;
        if (plot || scroll) {
            if (!fft) fft = std::make_unique<analysis::Transform>();
        } else fft.reset();
        reset();
    }
    const AnalysisFrame& frame() const noexcept { return result; }

    bool update(SpectrumQueue& source, double nowMs) noexcept {
        MeterInterval interval;
        const auto previous = result.streamRevision;
        const auto ticket = source.drain([&](const SpectrumQueue::Packet& p) {
            if (p.segment != segment || p.rate != result.rate || p.ticket != stream) {
                reset();
                segment = p.segment;
                stream = p.ticket;
                result.rate = p.rate;
                ring.latency = p.latency < 0 ? Delay : std::min(p.latency, 4*Delay);
                interval = {};
            }
            lastPacket = nowMs;
            interval.add(SpectrumQueue::chunk, p.block);
            holdMs = interval.hold(1000.0 / p.rate);
            // Even an abnormal sub-audio host rate cannot trigger more
            // than one transform per packet.
            const double cadence = std::max(p.rate, 30.0 * SpectrumQueue::chunk);
            for (int i = 0; i < SpectrumQueue::chunk; ++i) {
                if (!ring.append(p.channels[0][i], p.channels[1][i],
                                 p.channels[2][i], p.channels[3][i])) continue;
                // Advance from audio time, independent of repaint cadence.
                if (scroll && (phase += 30.0) >= cadence) {
                    phase -= cadence;
                    appendColumn();
                }
            }
        });
        if (stream && (ticket != stream || nowMs - lastPacket > holdMs)) {
            if (stream == ticket) source.reset();
            reset();
        }
        result.discontinuity = result.streamRevision != previous;
        if (ring.endFrame == result.endFrame) return result.discontinuity;
        result.live = true;
        result.endFrame = ring.endFrame;
        result.validFrames = int(std::min<std::uint64_t>(ring.endFrame, ring.size));
        if (samples) for (int i = 0; i < 4; ++i) {
            const auto& lane = ring.history[i];
            std::rotate_copy(lane.begin(), lane.begin() + ring.head, lane.end(), result.samples[i].begin());
        }
        // Until the first wrap, valid frames form a prefix. Afterwards every
        // slot is valid and the level statistics are independent of order.
        auto measure = [&](int lane, AnalysisFrame::Spectrum& bins) {
            auto m = analysis::levels(ring.history[lane].data(),
                                      ring.history[lane + 1].data(), result.validFrames);
            const unsigned needed = lane == 0 ? (shader::Input | shader::Delta)
                                               : (shader::Output | shader::Delta | shader::PeakHz);
            if (plot & needed) {
                if (ring.audible) m.peakHz = fft->measure(ring.history, ring.head, lane, result.rate, bins);
                else bins.fill(AnalysisLevels::floorDb);
            }
            return m;
        };
        result.inputLevels = measure(0, result.input);
        result.outputLevels = measure(2, result.output);
        if (plot & shader::Delta)
            for (int i = 0; i < result.bins; ++i) result.delta[i] = result.output[i] - result.input[i];
        return true;
    }

private:
    void reset() noexcept {
        ring.clear();
        result.clear();
        stream = 0;
        phase = 0;
    }
    void appendColumn() noexcept {
        auto& column = result.waterfall[result.head];
        column.fill(AnalysisLevels::floorDb);
        if (ring.audible) {
            AnalysisFrame::Spectrum values;
            fft->measure(ring.history, ring.head, 2, result.rate, values);
            // Reduce wide high-frequency bands by maximum. Duplicate the
            // nearest measured bin where the log grid is denser than the FFT.
            int lo = 1;
            for (int y = 0; y < result.rows; ++y) {
                const int hi = edges[y];
                if (lo > hi) column[y] = values[nearest[y]];
                else column[y] = *std::max_element(values.begin() + lo, values.begin() + hi + 1);
                lo = hi + 1;
            }
        }
        result.head = (result.head + 1) % result.columns;
        ++result.historyRevision;
    }

    AnalysisHistory<Delay> ring;
    AnalysisFrame result;
    std::unique_ptr<analysis::Transform> fft;
    std::uint64_t segment = 0, stream = 0;
    double lastPacket = 0, holdMs = 120, phase = 0;
    unsigned plot = 0;
    bool scroll = false, samples = true;
    std::array<int, AnalysisFrame::rows> edges {}, nearest {};
};

// One worker owns the FIFO and transform. The message thread sees a stable
// snapshot until the next successful poll. Neither side waits on the other
// for a paint. A late consumer receives the most recent complete frame.
template <int Delay>
class NativeAnalysis final : private juce::Thread {
public:
    explicit NativeAnalysis(SpectrumQueue& q) : juce::Thread("MUD analysis"), source(q) {}
    ~NativeAnalysis() override { stop(); }

    void demand(bool wanted, bool visible, unsigned spectrum = shader::All, bool waterfall = true, bool waveform = true) {
        const bool next = wanted && visible;
        if (next == requested && spectrum == plot && waterfall == scroll && waveform == samples) return;
        stop();
        requested = next;
        samples = waveform;
        plot = spectrum;
        scroll = waterfall;
        start();
    }
    void pause(bool value) {
        if (value == paused) return;
        paused = value;
        if (paused) stop();
        else start();
    }
    const AnalysisFrame& frame() const noexcept {
        if (frames) return frames[current];
        static const AnalysisFrame empty;
        return empty;
    }
    bool poll() noexcept {
        int slot = mailbox.load(std::memory_order_acquire);
        if (slot < pending || !mailbox.compare_exchange_strong(slot, current, std::memory_order_acq_rel))
            return false;
        current = slot & 1;
        frames[current].discontinuity = frames[current].streamRevision != previous;
        previous = frames[current].streamRevision;
        return true;
    }

private:
    void start() {
        if (!requested || paused) return;
        if (!engine) engine = std::make_unique<AnalysisStream<Delay>>();
        if (!frames) frames = std::make_unique<AnalysisFrame[]>(2);
        engine->configure(plot, scroll, samples);
        if (frames[current].live) publish(engine->frame());
        source.listen(true);
        if (!startThread(Priority::low)) source.listen(false);
    }
    void stop() {
        if (isThreadRunning()) {
            stopThread(-1);
            source.listen(false);
        }
        mailbox.store(1 - current);
    }
    void run() override {
        while (!threadShouldExit()) {
            if (engine->update(source, juce::Time::getMillisecondCounterHiRes())) {
                publish(engine->frame());
            }
            // Waveform-only views can track high refresh displays. Spectral
            // transforms keep their independent, more expensive cadence.
            wait(plot || scroll ? 15 : 6);
        }
    }
    void publish(const AnalysisFrame& value) noexcept {
        const int slot = mailbox.exchange(writing, std::memory_order_acq_rel) & 1;
        frames[slot].publishFrom(value, plot, scroll, samples);
        mailbox.store(slot | pending, std::memory_order_release);
    }
    SpectrumQueue& source;
    bool samples = true;
    unsigned plot = 0;
    bool requested = false, paused = false, scroll = false;
    std::unique_ptr<AnalysisStream<Delay>> engine;
    std::unique_ptr<AnalysisFrame[]> frames;
    static constexpr int writing = -1, pending = 2;
    int current = 0;
    std::uint64_t previous = 0;
    std::atomic<int> mailbox { 1 };
};

} // namespace mud::host
