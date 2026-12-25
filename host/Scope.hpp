#pragma once
#include "AnalysisHistory.hpp"
#include <juce_core/juce_core.h>
#include <algorithm>
#include <array>
#include <atomic>
#include <cmath>
#include <cstdint>
#include <limits>
#include <optional>

namespace mud::host {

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
        int block, latency;
    };
    int latency = -1;

    // Preparation is serialized with DSP. Either side can invalidate the
    // queued stream before the first new 256-frame packet is complete.
    void prepare(double rate, int delay = -1) noexcept {
        sampleRate = rate;
        latency = delay;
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
                    packet.latency = latency;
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

} // namespace mud::host
