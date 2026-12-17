#define MUD_SHADER 1
#include "NativeShader.hpp"
#include <chrono>
#include <iostream>
#include <thread>
#include <stdexcept>

namespace {
using namespace mud::host;
struct Control {
    float normalized;
    float getValue() const noexcept { return normalized; }
};

void check(bool condition, const char* message) {
    if (!condition) throw std::runtime_error(message);
}
void near(int observed, int expected) {
    if (std::abs(observed - expected) <= 2) return;
    std::cerr << "observed " << observed << ", expected " << expected << '\n';
    throw std::runtime_error("unexpected shader pixel");
}

void verify() {
    auto gpu = MTLCreateSystemDefaultDevice();
    check(gpu != nil, "requires Metal GPU");
    std::cout << "GPU " << gpu.name.UTF8String << std::endl;
    [gpu release];

    SpectrumQueue q;
    q.prepare(48000);
    q.listen(true);
    AnalysisStream<0> analysis;
    analysis.configure(true, false);
    std::array<float, 4096> mono;
    for (int i = 0; i < 4096; ++i) mono[i] = std::sin(i * juce::MathConstants<double>::pi / 8);
    q.process(mono.data(), nullptr, 4096, [&] {
        for (auto& sample : mono) sample *= 0.5f;
    });
    check(analysis.update(q, 0), "missing live frame");
    Control p {0.25f};
    std::array<Control*, 1> controls { &p };
    NativeShader shader(R"(
float4 mud(float2 uv, constant MUD& u) {
    if (u.paramCount != 1 || !u.live || u.rate != 48000 || abs(u.peakHz - 3000) > 1
        || abs(u.input[256]) > 0.01 || abs(u.delta[256] + 6.02) > 0.01
        || abs(u.output[256] + 6.02) > 0.01 || abs(u.rms + 9.03) > 0.01
        || abs(u.peak + 6.02) > 0.01 || abs(u.correlation - 1.0) > 0.01
        || abs(u.monoLoss) > 0.01) return float4(1, 0, 0, 1);
    if (u.resolution.x > 1000) return float4(u.resolution / float2(2172, 1086), u.time > 0 ? 1 : 0, 1);
    return float4(uv, u.params[0], 0.5f);
}
)");
    auto wait = [&](int w, int h) {
        const auto start = juce::Time::getMillisecondCounterHiRes();
        while (!shader.tick(w, h, controls, analysis.frame())) {
            check(juce::Time::getMillisecondCounterHiRes() - start < 5000, "GPU result timeout");
            juce::Thread::sleep(2);
        }
    };
    auto sample = [&](int x, int y) {
        juce::Image image(juce::Image::ARGB, 80, 48, true, juce::SoftwareImageType());
        juce::Graphics g(image);
        g.fillAll(juce::Colours::black);
        shader.draw(g, { 7, 3, 65, 37 });
        near(image.getPixelAt(0, 0).getRed(), 0);
        return image.getPixelAt(x + 7, y + 3);
    };
    wait(65, 37);
    auto pixel = sample(12, 28);
    near(pixel.getRed(), int(128 * 12.5 / 65));
    near(pixel.getGreen(), int(128 * 28.5 / 37));
    near(pixel.getBlue(), 32);
    near(pixel.getAlpha(), 255);
    p.normalized = 0.75f;
    wait(65, 37);
    near(sample(12, 28).getBlue(), 96);
    const auto [w, h] = shader::extent(4096, 2048);
    check(w == 2172 && h == 1086, "large image should preserve aspect ratio");
    check(shader::extent(1680, 960) == std::make_pair(1680u, 960u), "Retina should remain full size");
    wait(4096, 2048);
    pixel = sample(30, 12);
    near(pixel.getRed(), 255);
    near(pixel.getGreen(), 255);
    near(pixel.getBlue(), 255);
    // Destroy a shader with another frame still in flight. No GPU callback
    // owns or accesses the C++ object.
    juce::Thread::sleep(35);
    shader.tick(4096, 2048, controls, analysis.frame());
}

// Drive the real, nonblocking Metal path on the same integral millisecond
// interval used by JUCE timers. Measure completed image copies, not requests.
// This catches implementations that skip every second refresh at 60/120 Hz.
void pace(int hz) {
    using Clock = std::chrono::steady_clock;
    auto node = juce::var(new juce::DynamicObject());
    node.getDynamicObject()->setProperty("fps", hz);
    NativeShader layer(R"(
float4 mud(float2 uv, constant MUD& u) {
    return float4(uv, u.custom[63], 1.0f);
}
)", node);
    std::array<Control*, 0> controls {};
    AnalysisFrame frame;
    std::array<float, 64> custom {};
    custom.back() = .5f;
    auto tick = [&] {
        @autoreleasepool { return layer.tick(840, 332, controls, frame, -1, custom); }
    };
    const auto started = Clock::now();
    while (!tick()) {
        check(Clock::now() - started < std::chrono::seconds(5), "shader warmup timeout");
        juce::Thread::sleep(1);
    }
    const auto step = std::chrono::milliseconds(1000 / hz);
    const auto begin = Clock::now();
    int completed = 0;
    for (auto due = begin + step; due <= begin + std::chrono::seconds(1); due += step) {
        std::this_thread::sleep_until(due);
        completed += tick();
    }
    const auto rate = completed / std::chrono::duration<double>(Clock::now() - begin).count();
    std::cout << hz << " Hz target at " << step.count() << " ms polling produced "
              << rate << " completed images/s" << std::endl;
    check(rate > hz * .80 && rate < hz * 1.1, "unexpected live shader cadence");
}
}

int main() {
    @autoreleasepool {
        verify();
        pace(60);
        pace(120);
        std::cout << "Metal shader checks passed\n";
    }
}
