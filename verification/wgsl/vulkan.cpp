// Exercise the production render pass headlessly, without a JUCE window.
#define MUD_VULKAN_TEST
#include "VulkanShader.hpp"
#include <cassert>
#include <fstream>
#include <iostream>

using namespace mud::host::shader;
static void load(VulkanPass& pass, const char* path) {
    std::ifstream file(path);
    std::string hex;
    file >> hex;
    assert(pass.init(hex));
}

static void probe() {
    VulkanPass pass;
    load(pass, "UniformProbe.hex");
    Uniforms u {};
    u.width = 256;
    u.height = 128;
    const auto* image = pass.render(u);
    assert(image && image[0] == 0 && image[3] == 255);
    u.live = 1;
    u.rate = 48000;
    u.paramCount = 2;
    u.params[0] = 0.25;
    u.params[1] = 0.5;
    u.input[256] = u.delta[256] = -6.0206f;
    u.output[256] = u.peak = -12.0412f;
    u.rms = -15.0515f;
    u.peakHz = 3000;
    u.correlation = 1;
    u.time = 0.2f;
    image = pass.render(u);
    assert(image);
    auto check = [&](int x, int y, int r, int g, int b, int a) {
        const auto* p = image + (256 * y + x) * 4;
        assert(abs(r - p[2]) <= 1 && abs(g - p[1]) <= 1 && abs(b - p[0]) <= 1 && abs(a - p[3]) <= 1);
    };
    check(32, 32, 64, 128, 255, 255);
    check(96, 32, 77, 154, 77, 255);
    check(160, 32, 192, 154, 128, 255);
    check(224, 32, 255, 255, 0, 255);
    check(224, 96, 128, 128, 26, 128);
    u.width = 128;
    u.height = 64;
    image = pass.render(u);
    assert(image && image[2] == 64);
    std::cout << "Vulkan uniforms, UV, alpha, time, resubmission and resize passed\n";
}

int main() {
    probe();
    VulkanPass pass;
    load(pass, "Prism.hex");
    Uniforms u {};
    u.width = 840;
    u.height = 332;
    u.paramCount = 3;
    u.params[0] = 280.f / 720.f;
    u.params[1] = 0.4f / 0.78f;
    u.params[2] = 0.38f;
    u.rms = u.peak = -144;
    u.input.fill(-144);
    u.output.fill(-144);
    const auto* image = pass.render(u);
    assert(image);
    std::ofstream("Prism.bgra", std::ios::binary).write(reinterpret_cast<const char*>(image), 840*332*4);
    unsigned bright = 0;
    for (int y = 0; y < 330; ++y) for (int x = 224; x < 616; ++x) {
        const auto* p = image + (840 * y + x) * 4;
        bright += p[0] + p[1] + p[2] > 300;
    }
    assert(bright > 16000 && bright < 20000);
    std::cout << "Vulkan Prism rendered " << bright << " bright pixels\n";
}
