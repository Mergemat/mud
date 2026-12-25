#pragma once
#include "ShaderData.hpp"
#include <cstring>
#include <string>
#include <vector>

namespace mud::host::shader {

struct PixelData {
    uint32_t width = 0, height = 0;
    std::vector<uint8_t> rgba;
};

struct Resource {
    enum Kind { Uniform, Buffer, Texture, Sampler };
    Kind kind {};
    uint32_t binding = 0, slot = 0, stages = 0, bytes = 0;
    PixelData image;
    struct Word { uint32_t bits; int param; };
    std::vector<Word> words;

    void update(void* dest, const std::vector<float>& values) const {
        auto* data = static_cast<uint8_t*>(dest);
        for (const auto& word : words) {
            if (unsigned(word.param) < values.size())
                std::memcpy(data, &values[size_t(word.param)], 4);
            else
                std::memcpy(data, &word.bits, 4);
            data += 4;
        }
    }
};

struct KernelStep {
    std::string entry, metal;
    std::array<uint32_t, 3> groups {}, threads {};
    std::vector<uint32_t> shared;
    std::array<uint32_t, 3> grid(unsigned width, unsigned height) const {
        auto result = groups;
        if (!result[0]) result[0] = (width - 1) / threads[0] + 1;
        if (!result[1]) result[1] = (height - 1) / threads[1] + 1;
        return result;
    }
};

struct Plan {
    uint32_t passes = 1;
    unsigned spectra = All;
    bool discard = true;
    PixelData asset;
    std::vector<Resource> resources;
    std::vector<KernelStep> kernels;
    std::vector<uint32_t> sizes;
    bool needsSampler() const {
        if (passes > 1 || asset.width) return true;
        for (const auto& r : resources)
            if (r.kind == Resource::Texture || r.kind == Resource::Sampler) return true;
        return false;
    }
    // Two history surfaces plus at most two alternating intermediate targets.
    unsigned surfaces() const { return passes == 1 ? 0 : std::min(4u, passes); }
    static unsigned output(unsigned i, unsigned parity) { return i == 0 ? parity : 2 + ((i - 1) & 1); }
};

template<class Controls>
void capture(std::vector<float>& values, const Controls& controls) {
    values.resize(controls.size());
    for (size_t i = 0; i < values.size(); ++i) values[i] = controls[i]->getValue();
}

} // namespace mud::host::shader

#ifndef MUD_VULKAN_TEST
#include <juce_graphics/juce_graphics.h>
namespace mud::host::shader {

// Parse and decode once on the compiler worker. The render loop sees typed
// resources and numeric slots only, with no lookups by WGSL name.
inline bool decodeImage(PixelData& out, const juce::String& url) {
    juce::MemoryOutputStream bytes;
    if (!url.startsWith("data:image/png;base64,")
        || !juce::Base64::convertFromBase64(bytes, url.fromFirstOccurrenceOf(",", false, false))) return false;
    juce::MemoryInputStream stream(bytes.getData(), bytes.getDataSize(), false);
    auto image = juce::PNGImageFormat().decodeImage(stream);
    if (image.isNull()) return false;
    juce::Image::BitmapData pixels(image, juce::Image::BitmapData::readOnly);
    out.width = uint32_t(pixels.width);
    out.height = uint32_t(pixels.height);
    out.rgba.resize(size_t(out.width) * out.height * 4);
    auto* dst = out.rgba.data();
    for (int y = 0; y < pixels.height; ++y) for (int x = 0; x < pixels.width; ++x) {
        const auto c = pixels.getPixelColour(x, y);
        *dst++ = c.getRed(); *dst++ = c.getGreen(); *dst++ = c.getBlue(); *dst++ = c.getAlpha();
    }
    return true;
}

inline unsigned spectrumDemand(const juce::var& gpu) {
    return unsigned(int(gpu.getProperty("spectra", bool(gpu.getProperty("fft", true)) ? int(All) : 0)));
}

inline bool readPlan(Plan& plan, const juce::var& node) {
    const auto number = [](const juce::var& v) { return uint32_t(juce::int64(v)); };
    plan.passes = number(node.getProperty("passes", 1));
    if (!plan.passes) return false;
    const auto url = node["image"].toString();
    if (url.isNotEmpty() && !decodeImage(plan.asset, url)) return false;
    const auto& gpu = node["gpu"];
    plan.spectra = spectrumDemand(gpu);
    plan.discard = bool(gpu.getProperty("discard", true));
    if (auto* list = gpu["resources"].getArray()) for (const auto& data : *list) {
        auto& r = plan.resources.emplace_back();
        r.slot = number(data["slot"]);
        r.binding = number(data["binding"]);
        r.stages = number(data["stages"]);
        r.bytes = number(data["bytes"]);
        const auto type = data["kind"].toString();
        if (type == "Uniform") {
            r.kind = Resource::Uniform;
            if (auto* words = data["values"].getArray()) for (const auto& v : *words)
                r.words.push_back({number(v["bits"]), int(v.getProperty("param", -1))});
            if (r.words.size() > r.bytes / 4) return false;
        } else if (type == "Buffer") r.kind = Resource::Buffer;
        else if (type == "Sampler") r.kind = Resource::Sampler;
        else if (type == "Texture") {
            r.kind = Resource::Texture;
            const auto* images = node["images"].getArray();
            const int index = data["image"];
            if (!images || !juce::isPositiveAndBelow(index, images->size())
                || !decodeImage(r.image, (*images)[index].toString())) return false;
        } else return false;
    }
    if (auto* list = gpu["sizes"].getArray())
        for (const auto& v : *list) plan.sizes.push_back(number(v));
    if (auto* list = gpu["kernels"].getArray()) for (const auto& data : *list) {
        auto& k = plan.kernels.emplace_back();
        k.entry = data["entry"].toString().toStdString();
        k.metal = data["metal"].toString().toStdString();
        for (int i = 0; i < 3; ++i) {
            k.groups[i] = number(data["groups"][i]);
            k.threads[i] = number(data["threads"][i]);
            if (!k.threads[i]) return false;
        }
        if (auto* shared = data["shared"].getArray())
            for (const auto& v : *shared) k.shared.push_back(number(v));
    }
    return true;
}
} // namespace mud::host::shader
#endif
