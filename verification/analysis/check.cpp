// Build and run with verification/analysis/check.sh on macOS.
#include "NativeAnalysis.hpp"
#include <chrono>
#include <complex>
#include <iostream>
#include <numeric>
#include <stdexcept>
#include <vector>

namespace mud::probe { void start(); unsigned finish(); }

namespace {
using namespace mud::host;
constexpr int n = AnalysisFrame::size;
constexpr double pi = 3.14159265358979323846;
using Lane = std::array<float, n>;

void check(bool condition, const char* reason) {
    if (!condition) throw std::runtime_error(reason);
}
void near(double actual, double expected, double tolerance = 0.00002) {
    if (!(std::abs(actual - expected) <= tolerance)) {
        std::cerr << "observed " << actual << ", expected " << expected << '\n';
        throw std::runtime_error("unexpected measurement");
    }
}

// Independent direct DFT for each real channel. Use the cosine definition
// of Hann and explicit per-channel amplitude calibration.
double reference(const Lane& left, const Lane& right, int k) {
    std::complex<double> l {}, r {};
    for (int i = 0; i < n; ++i) {
        const auto phase = std::polar(1.0, -2 * pi * k * i / n);
        const auto weight = phase * (0.5 - 0.5 * std::cos(2 * pi * (i + 0.5) / n));
        l += double(left[i]) * weight;
        r += double(right[i]) * weight;
    }
    double gain = (k == 0 || k == n / 2 ? 2. : 4.) / n;
    return std::max(-144., 10 * std::log10((std::norm(l) + std::norm(r)) * 0.5 * gain * gain));
}

void calibration() {
    SpectrumQueue q;
    q.prepare(48000);
    q.listen(true);
    AnalysisStream<0> a;
    a.configure(true, true);
    Lane left, right;
    for (int i = 0; i < n; ++i) {
        left[i] = float(std::sin(2 * pi * 256 * i / n));
        right[i] = -left[i];
    }
    q.process(left.data(), right.data(), n, [&] {
        for (int i = 0; i < n; ++i) right[i] = left[i] *= 0.5f;
    });
    check(a.update(q, 0), "missing first packet");
    const auto& f = a.frame();
    check(f.discontinuity && f.live && f.validFrames == n && f.endFrame == n, "startup status");
    near(f.input[256], 0);
    near(f.output[256], -6.02059991);
    near(f.delta[256], -6.02059991);
    near(f.inputLevels.rms, -3.01029996);
    near(f.outputLevels.rms, -9.03089987);
    near(f.outputLevels.peak, -6.02059991);
    near(f.inputLevels.correlation, -1);
    near(f.outputLevels.correlation, 1);
    near(f.inputLevels.peakHz, 3000);
    near(f.outputLevels.peakHz, 3000);
    check(f.inputLevels.hasCorrelation && f.inputLevels.monoNull, "anti-phase fold");
    near(f.outputLevels.monoLoss, 0);

    for (int i = 0; i < n; ++i) {
        left[i] = float(0.25 + std::cos(2 * pi * 59.4 * i / n) * 0.75);
        right[i] = float(std::sin(2 * pi * 1999.33 * i / n) * 0.8 + (i % 2 ? 0.1 : -0.1));
    }
    q.process(left.data(), right.data(), n, [] {});
    check(a.update(q, 50) && !f.discontinuity, "continuous frame");
    for (int k : {0, 1, 2, 43, 59, 60, 68, 100, 512, 1999, 2000, 2047, 2048}) {
        near(f.input[k], reference(left, right, k), 0.0001);
        near(f.delta[k], 0);
    }

    left.fill(1);
    right.fill(0);
    q.process(left.data(), right.data(), n, [&] {
        for (int i = 0; i < n; ++i) left[i] = right[i] = i % 2 ? -1 : 1;
    });
    check(a.update(q, 100), "DC and Nyquist");
    near(f.input[0], -3.01029996);
    near(f.output[n / 2], 0);
    near(f.outputLevels.peakHz, 24000);
    near(f.inputLevels.monoLoss, 3.01029996);
    check(!f.inputLevels.hasCorrelation, "constant channel");
    left.fill(0);
    left[123] = std::numeric_limits<float>::quiet_NaN();
    left[n-1] = std::numeric_limits<float>::infinity();
    q.process(left.data(), nullptr, n, [] {});
    check(a.update(q, 200), "silence");
    near(f.inputLevels.rms, -144);
    near(f.outputLevels.peak, -144);
    near(f.input[0], -144);
    near(f.samples[3].back(), 0);
    check(!f.outputLevels.hasCorrelation && !f.outputLevels.monoNull, "silent readout");
    check(!a.update(q, 300) && a.update(q, 500) && !f.live && !a.update(q, 800), "one idle clear");
}

template<int delay>
void alignment() {
    SpectrumQueue q;
    q.prepare(96000);
    q.listen(true);
    AnalysisStream<delay> a;
    a.configure(false, false);
    std::array<float, 499> mono;
    int sent = 0;
    for (int len : {17, 256, 499, 73, 301, 256, 100}) {
        for (int p = 0; p < 8; ++p) {
            for (int i = 0; i < len; ++i) mono[i] = float(sent + i + 1);
            q.process(mono.data(), nullptr, len, [&] {
                for (int i = 0; i < len; ++i) mono[i] -= delay;
            });
            sent += len;
            a.update(q, sent / 96.);
            const auto& f = a.frame();
            const int valid = std::max(0, sent / 256 * 256 - delay);
            check(f.endFrame == std::uint64_t(valid) && f.live == bool(valid), "latency warmup");
            check(f.samples[0] == f.samples[3], "dry/wet mismatch");
            near(f.samples[0].back(), valid);
            near(f.output[1], -144); // No spectrum requested.
        }
    }
    q.prepare(44100);
    for (int i = 0; i < delay / 256 + 1; ++i) {
        mono.fill(0.5f);
        q.process(mono.data(), nullptr, 256, [] {});
    }
    check(a.update(q, 1000) && a.frame().discontinuity, "reset");
    near(a.frame().rate, 44100);
    near(a.frame().inputLevels.rms, -6.02059991);
    near(a.frame().samples[0][0], 0);
    for (int i = 0; i < 160; ++i) q.process(mono.data(), nullptr, 256, [] {});
    check(a.update(q, 1010), "drain overflow");
    q.process(mono.data(), nullptr, 256, [] {});
    check(a.update(q, 1020) && a.frame().discontinuity, "unmarked overflow");
    check(a.frame().endFrame == std::uint64_t(std::max(0, 256 - delay)), "old frames after gap");
}

void history() {
    SpectrumQueue q;
    q.prepare(48000);
    q.listen(true);
    AnalysisStream<0> a;
    a.configure(false, true);
    const auto& f = a.frame();
    Lane mono;
    std::uint64_t first = 0;
    // Irregular update cadence over seven seconds, including ring wrap.
    for (int chunk = 0; chunk < 84; ++chunk) {
        for (int i = 0; i < n; ++i) mono[i] = float(std::sin(2 * pi * 256 * i / n));
        q.process(mono.data(), nullptr, n, [] {});
        if (chunk % 3 == 2) {
            check(a.update(q, chunk * n / 48.), "history tick");
            const auto count = f.endFrame * 30 / 48000;
            if (!first) first = f.historyRevision - count;
            check(f.historyRevision == first + count, "spectrogram timing");
        }
    }
    for (int x = 0; x < f.columns; ++x) near(f.historyHz(x, 3000), 0);
    near(f.historyHz(0, 24001), -144);
    near(f.historyHz(0, -10), -144);
    near(f.output[256], -144);
    q.reset();
    check(a.update(q, 9000) && !f.live, "stale waterfall");
    near(f.historyHz(179, 3000), -144);
}

void lifecycle() {
    SpectrumQueue q;
    q.prepare(48000);
    NativeAnalysis<0> worker(q);
    Lane mono;
    auto send = [&](float level) {
        mono.fill(level);
        q.process(mono.data(), nullptr, n, [] {});
    };
    auto expect = [&](float level) {
        for (int i = 0; i < 200; ++i) {
            if (worker.poll() && worker.frame().live) {
                const auto& f = worker.frame();
                check(f.discontinuity && f.endFrame == n, "old frames on restart");
                near(f.samples[3].back(), level);
                return;
            }
            juce::Thread::sleep(2);
        }
        throw std::runtime_error("missing worker result");
    };
    worker.demand(true, false);
    send(0.8f);
    worker.demand(true, true);
    send(0.1f);
    expect(0.1f);
    worker.pause(true);
    send(0.25f);
    check(!worker.poll(), "paused worker published");
    near(worker.frame().samples[3].back(), 0.1f);
    worker.pause(false);
    send(0.5f);
    expect(0.5f);
    worker.demand(false, true);
    send(0.7f);
    worker.demand(true, true, false, false);
    send(1);
    expect(1);
    near(worker.frame().output[0], -144);
}

// Prevent elimination of the render and worker publication in optimized builds.
__attribute__((noinline)) void invert(float* left, float* right, int block) noexcept {
    for (int i = 0; i < block; ++i) {
        left[i] = -left[i];
        right[i] = -right[i];
    }
}

__attribute__((noinline)) void copyFrame(AnalysisFrame& dest, const AnalysisFrame& src) {
    dest = src;
}

void benchmark(int block, bool active) {
    using Clock = std::chrono::steady_clock;
    constexpr int count = 2000, frames = 768;
    SpectrumQueue q;
    q.prepare(48000);
    q.listen(active);
    AnalysisStream<0> a;
    a.configure(true, true);
    AnalysisFrame display;
    std::array<float, frames> left, right;
    for (int i = 0; i < frames; ++i) {
        left[i] = float(std::cos(2 * pi * 64 * i / frames));
        right[i] = float(std::sin(2 * pi * 64 * i / frames));
    }
    std::vector<double> callbacks, analysis;
    for (int i = 0; i < count + 50; ++i) {
        for (int j = 0; j < frames; j += block) {
            auto* l = left.data() + j;
            auto* r = right.data() + j;
            mud::probe::start();
            const auto start = Clock::now();
            q.process(l, r, block, [&] { invert(l, r, block); });
            const auto end = Clock::now();
            check(mud::probe::finish() == 0, "C++ allocation in audio callback");
            if (i >= 50) callbacks.push_back(std::chrono::duration<double, std::micro>(end - start).count());
        }
        if (!active) continue;
        const auto start = Clock::now();
        check(a.update(q, 16. * i), "worker missed a block");
        copyFrame(display, a.frame());
        const auto done = Clock::now();
        if (i >= 50) analysis.push_back(std::chrono::duration<double, std::micro>(done - start).count());
    }
    near(left[0], 1);
    check(display.live == active, "worker activation");
    if (active) {
        near(display.samples[0].back(), -left.back());
        near(display.samples[3].back(), right.back());
    }
    auto report = [&](const char* workload, auto& elapsed, double deadline) {
        std::sort(elapsed.begin(), elapsed.end());
        auto n = elapsed.size();
        std::cout << block << " frames " << workload << " (us) mean "
                  << std::accumulate(elapsed.begin(), elapsed.end(), 0.) / n
                  << ", p50 " << elapsed[n/2] << ", p99 " << elapsed[n*99/100]
                  << ", max " << elapsed.back() << ", misses "
                  << (elapsed.end() - std::lower_bound(elapsed.begin(), elapsed.end(), deadline))
                  << '/' << n << " at " << deadline << " us\n";
    };
    report(active ? "capture on" : "capture off", callbacks, block * 1e6 / 48000.);
    if (active) report("worker analysis + copy", analysis, 16000.);
}
}

int main() {
    calibration();
    alignment<72>();
    alignment<maxLatencySamples>();
    history();
    lifecycle();
    for (int block : {32, 128}) {
        benchmark(block, false);
        benchmark(block, true);
    }
    std::cout << "Native analysis checks passed\n";
}
