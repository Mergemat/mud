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

// Automation can split a single host buffer into many render calls. A
// short final call says little about when the next buffer will arrive.
// Count the samples received in this display tick, limiting the inferred
// buffer to 8192 frames so a long GUI pause cannot freeze the meters.
// A larger single render call still gets its actual duration.
struct MeterInterval {
    void add(int frames, int block) noexcept {
        received += static_cast<size_t>(frames);
        longest = std::max(longest, block);
    }
    double hold(double msPerFrame) const noexcept {
        const int burst = static_cast<int>(std::min<size_t>(received, 8192));
        return std::max(120.0, 2.0 * std::max(longest, burst) * msPerFrame);
    }
    size_t received = 0;
    int longest = 0;
};

// One producer (audio), one consumer (editor). Publish a whole render call,
// even if it ends between trace samples. The writer folds an unread batch
// into the next one, keeping every peak and only the latest 256 trace points.
class Scope final {
public:
    struct Frame {
        std::array<float, 256> samples {};
        float left = 0, right = 0;
        double holdMs = 120;
        std::uint64_t ticket = 0;
    };

    // Only the editor changes the low bit. Resets preserve it and invalidate
    // old batches, including a write in flight when the editor was closed.
    void setActive(bool active) noexcept {
        const bool wasActive = (request.load(std::memory_order_relaxed) & 1) != 0;
        if (wasActive != active) request.fetch_add(1, std::memory_order_release);
    }
    void reset() noexcept { request.fetch_add(2, std::memory_order_release); }

    void prepare(double rate) noexcept {
        stride = std::max(1, static_cast<int>(std::round(rate / 24000.0)));
        msPerFrame = 1000.0 / rate;
        reset();
    }

    void push(const float* left, const float* right, int count) noexcept {
        const auto ticket = request.load(std::memory_order_acquire);
        if ((ticket & 1) == 0 || count <= 0) return;
        if (capturing != ticket) {
            capturing = ticket;
            countdown = 0;
        }

        // Claim the available slot. If the editor took the pending batch,
        // it returned its spare slot in the very same atomic exchange.
        const auto state = mailbox.exchange(writing, std::memory_order_acq_rel);
        const int slot = state & 1;
        auto& batch = slots[slot];
        if (!(state & pending) || batch.ticket != ticket) {
            batch.ticket = ticket;
            batch.left = batch.right = 0;
            batch.count = 0;
            batch.interval = {};
        }
        for (int i = 0; i < count; ++i) {
            batch.left = std::max(batch.left, std::abs(left[i]));
            batch.right = std::max(batch.right, std::abs(right[i]));
            if (countdown-- > 0) continue;
            countdown = stride - 1;
            batch.samples[batch.count++ % batch.samples.size()] = left[i] * 0.5f + right[i] * 0.5f;
        }
        batch.interval.add(count, count);
        batch.holdMs = batch.interval.hold(msPerFrame);
        mailbox.store(slot | pending, std::memory_order_release);
    }

    bool drain(Frame& output, bool retainPeaks = false) noexcept {
        // Never read a slot while it is being written. On contention the
        // next tick picks up the accumulated batch. Neither side spins.
        int state = mailbox.load(std::memory_order_acquire);
        const bool fresh = (state & pending) &&
            mailbox.compare_exchange_strong(state, spare, std::memory_order_acq_rel);
        const auto ticket = request.load(std::memory_order_acquire);
        if (output.ticket != ticket) {
            output = {};
            output.ticket = ticket;
        }
        if (!fresh) return false;
        spare = state & 1;
        const auto& batch = slots[spare];
        if (batch.ticket != ticket) return false;

        auto& trace = output.samples;
        if (batch.count >= trace.size()) {
            const auto head = batch.count % trace.size();
            std::rotate_copy(batch.samples.begin(), batch.samples.begin() + head, batch.samples.end(), trace.begin());
        } else if (batch.count > 0) {
            std::move(trace.begin() + batch.count, trace.end(), trace.begin());
            std::copy_n(batch.samples.begin(), batch.count, trace.end() - batch.count);
        }
        // The GUI can consume several batches while WebKit handles one
        // event. Keep both peaks until the next actual delivery.
        output.left = retainPeaks ? std::max(output.left, batch.left) : batch.left;
        output.right = retainPeaks ? std::max(output.right, batch.right) : batch.right;
        output.holdMs = batch.holdMs;
        return true;
    }

private:
    // Low bit selects one of two slots. The other slot belongs exclusively
    // to the consumer. Only the audio thread can enter the writing state.
    static constexpr int pending = 2, writing = 4;
    static_assert(std::atomic<int>::is_always_lock_free && std::atomic<std::uint64_t>::is_always_lock_free);
    struct Batch : Frame {
        size_t count = 0;
        MeterInterval interval;
    };
    std::array<Batch, 2> slots {};
    std::atomic<int> mailbox { 0 };
    std::atomic<std::uint64_t> request { 0 };
    int spare = 1;
    std::uint64_t capturing = 0;
    double msPerFrame = 0;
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

    // Preparation is serialized with DSP. Either side can invalidate the
    // queued stream before the first new 256-frame packet is complete.
    void prepare(double rate) noexcept {
        sampleRate = rate;
        reset();
    }
    void reset() noexcept { request.fetch_add(2, std::memory_order_release); }

    template <class Render>
    void process(float* left, float* right, int count, Render render) noexcept {
        const auto ticket = request.load(std::memory_order_acquire);
        if ((ticket & 1) == 0) return render();
        const int capacity = fifo.getFreeSpace() * chunk;
        if (ticket != capturing || count > capacity - partial) {
            capturing = ticket;
            ++segment; // Drop a prefix on overflow, never splice across a gap.
            partial = 0;
        }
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
        request.fetch_add(1, std::memory_order_release);
        if (!on) fifo.finishedRead(fifo.getNumReady());
    }
    template <class Receive>
    std::uint64_t drain(Receive receive, int displayPackets = 0, int warmupFrames = 0) noexcept {
        const int ready = fifo.getNumReady();
        const auto ticket = request.load(std::memory_order_acquire);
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
            if (packets[start].ticket == ticket && hz > 96000.0 && (ready - maxPackets) * chunk <= 0.05 * hz)
                count = maxPackets;
        }
        auto batch = fifo.read(count);
        batch.forEach([&](int index) noexcept {
            const auto& packet = packets[index];
            if (packet.ticket == ticket) receive(packet);
        });
        return ticket;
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
    std::optional<juce::var> poll(double nowMs, bool canDeliver = true) {
        if (!listening) return std::nullopt;
        // Consume only on a delivery tick. A gesture update between ticks
        // must not drain history a second time before it can be displayed.
        if (nowMs - lastSent < (intervalMs() == 16 ? 13.0 : 1000.0 / 30.0)) return std::nullopt;
        MeterInterval interval;
        const auto ticket = source.drain([&](const SpectrumQueue::Packet& packet) noexcept {
            if (packet.segment != segment || packet.rate != rate) {
                clear();
                interval = {};
                segment = packet.segment;
                rate = packet.rate;
            }
            receiving = true;
            stream = packet.ticket;
            lastPacket = nowMs;
            interval.add(SpectrumQueue::chunk, packet.block);
            holdMs = interval.hold(1000.0 / rate);
            for (int i = 0; i < SpectrumQueue::chunk; ++i)
                append(packet.channels[0][i], packet.channels[1][i],
                       packet.channels[2][i], packet.channels[3][i]);
        }, canDeliver ? size / SpectrumQueue::chunk : 0, Delay - filled);
        if (receiving && (stream != ticket || nowMs - lastPacket > holdMs)) {
            receiving = false;
            if (stream == ticket) source.reset();
            clear();
        }
        // Keep the latency line and sample counter current under browser
        // backpressure. Only a delivered event consumes the pending history,
        // its discontinuity marker or the one-shot idle notification.
        if (!canDeliver) return std::nullopt;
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
    std::uint64_t stream = 0, segment = 0, endFrame = 0;
    double rate = 0, lastPacket = 0, lastSent = -1000, holdMs = 120;
    int head = 0, audible = 0, delayHead = 0, filled = 0;
    bool requested = false, listening = false, receiving = false;
    bool dirty = false, gap = true, sentLive = false;
};
} // namespace wave::host
