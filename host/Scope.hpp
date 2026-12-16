#pragma once
#include <juce_core/juce_core.h>
#include <algorithm>
#include <array>
#include <atomic>
#include <cmath>
#include <cstdint>
#include <limits>
#include <optional>

namespace wave::host {

// One producer (audio), one consumer (the editor timer). All slots exist before
// playback. A slow or absent view can only lose visual frames, never block DSP.
class Scope final {
public:
    struct Frame {
        std::array<float, 256> samples {};
        float left = 0, right = 0;
    };

    void setActive(bool active) noexcept {
        enabled.store(active, std::memory_order_relaxed);
    }

    void prepare(double rate) noexcept {
        stride = std::max(1, static_cast<int>(std::round(rate / 24000.0)));
        countdown = cursor = 0;
        partial = {};
    }

    void push(const float* left, const float* right, int count) noexcept {
        if (!enabled.load(std::memory_order_relaxed)) return;
        for (int i = 0; i < count; ++i) {
            partial.left = std::max(partial.left, std::abs(left[i]));
            partial.right = std::max(partial.right, std::abs(right[i]));
            if (countdown-- > 0) continue;
            countdown = stride - 1;
            partial.samples[cursor++] = left[i] * 0.5f + right[i] * 0.5f;
            if (cursor == partial.samples.size()) {
                // The write becomes visible to the consumer at scope exit.
                const auto slot = fifo.write(1);
                slot.forEach([this](int index) noexcept { frames[index] = partial; });
                cursor = 0;
                partial.left = partial.right = 0;
            }
        }
    }

    // Draw the most recent trace and both peaks over the entire refresh interval.
    bool drain(Frame& output) noexcept {
        if (fifo.getNumReady() == 0) return false;
        Frame result;
        auto batch = fifo.read(fifo.getNumReady());
        batch.forEach([&](int index) noexcept {
            const auto& frame = frames[index];
            result.samples = frame.samples;
            result.left = std::max(result.left, frame.left);
            result.right = std::max(result.right, frame.right);
        });
        output = result;
        return true;
    }
private:
    std::array<Frame, 16> frames {};
    juce::AbstractFifo fifo { static_cast<int>(frames.size()) };
    std::atomic<bool> enabled { false };
    Frame partial;
    size_t cursor = 0;
    int stride = 1, countdown = 0;
};

// A single producer reserves the same positions for the dry and processed
// samples. Only complete, paired packets enter the FIFO. Nothing in the editor
// owns callback memory, including while an editor is being opened or closed.
class SpectrumQueue final {
public:
    static constexpr int chunk = 256;
    struct Packet {
        std::array<std::array<float, chunk>, 4> channels;
        std::uint64_t ticket, segment;
        double rate;
        int block;
    };

    // Producer only. Preparation and state resets are serialized with DSP.
    void prepare(double rate) noexcept {
        sampleRate = rate;
        reset();
    }
    void reset() noexcept { ++segment; partial = 0; }

    template <class Render>
    void process(float* left, float* right, int count, Render render) noexcept {
        const auto ticket = request.load(std::memory_order_relaxed);
        if ((ticket & 1) == 0) return render();
        if (ticket != capturing) {
            capturing = ticket;
            reset();
        }
        const int capacity = fifo.getFreeSpace() * chunk;
        if (count > capacity - partial) reset(); // Drop a prefix, never splice across a gap.
        if (capacity == 0) return render();
        const int skip = std::max(0, count - capacity);
        const int total = partial + (count - skip);
        int start, n1, second, n2;
        fifo.prepareToWrite((total + chunk - 1) / chunk, start, n1, second, n2);
        // Only this thread writes. Free space can only increase between the
        // capacity check and the reservation. The final slot may stay private.
        jassert(n1 + n2 == (total + chunk - 1) / chunk);
        auto copy = [&](int lane) noexcept {
            int index = start, offset = partial;
            for (int i = skip; i < count;) {
                auto& packet = packets[index];
                if (lane == 0) {
                    packet.ticket = ticket;
                    packet.segment = segment;
                    packet.rate = sampleRate;
                    packet.block = count;
                }
                const int n = std::min(count - i, chunk - offset);
                std::copy_n(left + i, n, packet.channels[lane].data() + offset);
                std::copy_n((right ? right : left) + i, n, packet.channels[lane + 1].data() + offset);
                i += n;
                offset = 0;
                if (++index == slots) index = 0;
            }
        };
        copy(0);
        render(); // Exactly one original DSP call, regardless of display demand.
        copy(2);
        partial = total % chunk;
        if (total >= chunk) fifo.finishedWrite(total / chunk);
    }

    // Consumer only. A new ticket invalidates a half-packet in flight without
    // racing its writer or resetting a FIFO that may still be in use.
    void listen(bool on) noexcept {
        const auto current = request.load(std::memory_order_relaxed);
        if (((current & 1) != 0) == on) return;
        request.store(current + 1, std::memory_order_relaxed);
        if (!on) fifo.finishedRead(fifo.getNumReady());
    }
    void restart() noexcept { request.fetch_add(2, std::memory_order_relaxed); }

    template <class Receive>
    void drain(Receive receive, int displayPackets = 0, int warmupFrames = 0) noexcept {
        const auto ticket = request.load(std::memory_order_relaxed);
        const int ready = fifo.getNumReady();
        // Recover a short burst, including an 8192-frame callback arriving
        // during catch-up. Bound the extra display lag to two windows or
        // 50 ms, whichever is smaller. Longer stalls jump back to live audio.
        // Unpaired packets fill the alignment delay and cost no history.
        // Excluding them from the display budget avoids a second startup lag.
        const int maxPackets = displayPackets + warmupFrames / chunk;
        int count = ready;
        if (displayPackets > 0 && ready > maxPackets && ready <= maxPackets + 2 * displayPackets) {
            int start, first, second, last;
            fifo.prepareToRead(1, start, first, second, last);
            const double hz = packets[start].rate;
            // At ordinary rates a window already spans a full UI tick.
            // Keep the most recent window after a long message-loop pause.
            if (hz > 96000.0 && (ready - maxPackets) * chunk <= 0.05 * hz)
                count = maxPackets;
        }
        auto batch = fifo.read(count);
        batch.forEach([&](int index) noexcept {
            const auto& packet = packets[index];
            if (packet.ticket == ticket) receive(packet);
        });
    }
private:
    // 32768 usable frames cover one 34 ms refresh even at 768 kHz.
    static constexpr int slots = 129;
    static_assert(std::atomic<std::uint64_t>::is_always_lock_free);
    std::array<Packet, slots> packets {};
    juce::AbstractFifo fifo { slots };
    std::atomic<std::uint64_t> request { 0 };
    std::uint64_t capturing = 0, segment = 0;
    double sampleRate = 0;
    int partial = 0;
};

// Largest supported FFT plus eight 32-sample intervals in spread mode.
inline constexpr int maxLatencySamples = 8192 + 8 * 32;

// Message thread only. Native and web editors consume the same planar ring.
// The first wet samples after a discontinuity do not have a matching input
// until the analysis delay has filled. Omit those pairs from the history.
template <int Delay>
class SpectrumView final {
public:
    static_assert(Delay >= 0 && Delay <= maxLatencySamples);
    explicit SpectrumView(SpectrumQueue& q) : source(q) {}
    ~SpectrumView() { source.listen(false); }

    void demand(bool wanted, bool visible) noexcept {
        requested = wanted;
        if (!requested) sentLive = false;
        show(visible);
    }
    void show(bool visible) noexcept {
        const bool enabled = visible && requested;
        if (enabled == listening) return;
        listening = enabled;
        source.listen(enabled);
        clear();
        receiving = false;
    }

    // A 4096-sample snapshot spans only 21.33 ms at 192 kHz. Poll more
    // often only while a visible high-rate analyzer is receiving audio.
    int intervalMs() const noexcept { return listening && receiving && rate > 96000.0 ? 16 : 34; }

    // No value leaves the analysis key out. A void var explicitly clears an
    // earlier live display once, including when the host stops calling DSP.
    std::optional<juce::var> poll(double nowMs) {
        if (!listening) return std::nullopt;
        // Consume only on a delivery tick. A gesture update between ticks
        // must not drain history a second time before it can be displayed.
        if (nowMs - lastSent < (intervalMs() == 16 ? 13.0 : 1000.0 / 30.0)) return std::nullopt;
        source.drain([&](const SpectrumQueue::Packet& packet) noexcept {
            if (packet.segment != segment || packet.rate != rate) {
                clear();
                segment = packet.segment;
                rate = packet.rate;
            }
            receiving = true;
            lastPacket = nowMs;
            holdMs = std::max(120.0, 2000.0 * std::max(packet.block, SpectrumQueue::chunk) / rate);
            for (int i = 0; i < SpectrumQueue::chunk; ++i)
                append(packet.channels[0][i], packet.channels[1][i],
                       packet.channels[2][i], packet.channels[3][i]);
        }, size / SpectrumQueue::chunk, Delay - filled);
        if (receiving && nowMs - lastPacket > holdMs) {
            receiving = false;
            source.restart();
            clear();
        }
        if (audible == 0) {
            if (!sentLive) return std::nullopt;
            sentLive = false;
            lastSent = nowMs;
            return juce::var();
        }
        if (!dirty) return std::nullopt;
        static_assert(JUCE_LITTLE_ENDIAN && sizeof(float) == 4 && std::numeric_limits<float>::is_iec559);
        static_assert(sizeof(history) == 4 * size * sizeof(float));
        auto analysis = std::make_unique<juce::DynamicObject>();
        analysis->setProperty("rate", rate);
        analysis->setProperty("head", head);
        analysis->setProperty("endFrame", static_cast<double>(endFrame));
        analysis->setProperty("data", juce::Base64::toBase64(history.data(), sizeof(history)));
        if (gap) analysis->setProperty("discontinuity", true);
        dirty = gap = false;
        sentLive = true;
        lastSent = nowMs;
        return juce::var(analysis.release());
    }

private:
    void clear() noexcept {
        for (auto& lane : history) lane.fill(0);
        head = audible = delayHead = filled = 0;
        endFrame = 0;
        dirty = false;
        gap = true;
    }
    void append(float dryL, float dryR, float wetL, float wetR) noexcept {
        if constexpr (Delay > 0) {
            const auto prevL = delay[0][delayHead], prevR = delay[1][delayHead];
            delay[0][delayHead] = dryL;
            delay[1][delayHead] = dryR;
            if (++delayHead == Delay) delayHead = 0;
            if (filled < Delay) { ++filled; return; }
            dryL = prevL;
            dryR = prevR;
        }
        const auto finite = [](float v) { return std::isfinite(v) ? v : 0.0f; };
        history[0][head] = finite(dryL);
        history[1][head] = finite(dryR);
        history[2][head] = finite(wetL);
        history[3][head] = finite(wetR);
        // Keep listening when a processor mutes only its output.
        if (history[0][head] != 0 || history[1][head] != 0
            || history[2][head] != 0 || history[3][head] != 0)
            audible = size;
        else if (audible > 0)
            --audible;
        if (++head == size) head = 0;
        ++endFrame;
        dirty = true;
    }

    static constexpr int size = 4096;
    SpectrumQueue& source;
    std::array<std::array<float, size>, 4> history {};
    std::array<std::array<float, Delay>, 2> delay {};
    std::uint64_t segment = 0, endFrame = 0;
    double rate = 0, lastPacket = 0, lastSent = -1000, holdMs = 120;
    int head = 0, audible = 0, delayHead = 0, filled = 0;
    bool requested = false, listening = false, receiving = false;
    bool dirty = false, gap = true, sentLive = false;
};
} // namespace wave::host
