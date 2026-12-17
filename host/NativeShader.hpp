#pragma once
#if defined(MUD_SHADER) || defined(MUD_CHECK_SHADER)

#import <Metal/Metal.h>
#include <cstdint>
#include <string>

namespace mud::host::shader {

// Keep the build check and the plugin on exactly the same source and
// render-pipeline contract. Authors only supply the mud() function.
inline constexpr auto prefix = R"METAL(
#include <metal_stdlib>
using namespace metal;
struct MUD {
    float2 resolution;
    float time, rate;
    uint paramCount, live;
    float rms, peak, correlation, monoLoss, peakHz;
    float params[256], input[2049], output[2049], delta[2049], custom[64];
};
vertex float4 mudVertex(uint i [[vertex_id]]) {
    return float4(i == 1 ? 3.0f : -1.0f, i == 2 ? 3.0f : -1.0f, 0.0f, 1.0f);
}
#line 1 "Shader.metal"
)METAL";

inline constexpr auto suffix = R"METAL(
#line 1 "MUD.metal"
fragment float4 mudFragment(float4 pos [[position]], constant MUD& u [[buffer(0)]]) {
    float4 colour = saturate(mud(pos.xy / u.resolution, u));
    return float4(colour.rgb * colour.a, colour.a);
}
)METAL";

struct Pipeline final {
    id<MTLDevice> device = nil;
    id<MTLRenderPipelineState> state = nil, feedback = nil;
    std::string error;

    Pipeline() = default;
    Pipeline(const Pipeline&) = delete;
    Pipeline& operator=(const Pipeline&) = delete;
    ~Pipeline() { [state release]; [feedback release]; [device release]; }

    bool compile(const std::string& source) {
        device = MTLCreateSystemDefaultDevice();
        if (!device) {
            error = "No Metal device available";
            return false;
        }
        // The WGSL frontend has already generated both entry points and
        // the shared buffer declaration in the translated Metal module.
        const auto code = source.rfind("// MUD WGSL v1\n", 0) == 0 ? source : prefix + source + suffix;
        auto* text = [[[NSString alloc] initWithBytes:code.data() length:code.size()
            encoding:NSUTF8StringEncoding] autorelease];
        if (!text) {
            error = "Expected UTF-8 Metal source";
            return false;
        }
        NSError* problem = nil;
        id<MTLLibrary> library = [device newLibraryWithSource:text options:nil error:&problem];
        if (library) {
            auto* descriptor = [[[MTLRenderPipelineDescriptor alloc] init] autorelease];
            descriptor.vertexFunction = [[library newFunctionWithName:@"mudVertex"] autorelease];
            descriptor.fragmentFunction = [[library newFunctionWithName:@"mudFragment"] autorelease];
            descriptor.colorAttachments[0].pixelFormat = MTLPixelFormatBGRA8Unorm;
            if (descriptor.vertexFunction && descriptor.fragmentFunction)
                state = [device newRenderPipelineStateWithDescriptor:descriptor error:&problem];
            const bool multipass = source.rfind("// MUD WGSL v1\n// MUD feedback\n", 0) == 0;
            if (state && multipass) {
                descriptor.colorAttachments[0].pixelFormat = MTLPixelFormatRGBA16Float;
                feedback = [device newRenderPipelineStateWithDescriptor:descriptor error:&problem];
            }
            [library release];
            if (state && (!multipass || feedback)) return true;
        }
        const auto* message = problem.localizedDescription.UTF8String;
        error = message ? message : "Could not build the MUD Metal pipeline";
        return false;
    }
};

} // namespace mud::host::shader
#endif

#ifdef MUD_SHADER
#include "NativeAnalysis.hpp"
#include "ShaderData.hpp"
#include <juce_graphics/juce_graphics.h>
#include <cstring>
#include <new>
#include <vector>

namespace mud::host::shader {

// The queue serialises submissions. The first pass stores one frame of
// simulation state. Any subsequent HDR passes use separate scratch images.
// Only the display texture and readback data need a ring of in-flight slots.
struct Resources final {
    explicit Resources(unsigned count) : passes(count) {}
    const unsigned passes;
    std::array<id<MTLTexture>, 4> images {};
    id<MTLTexture> asset = nil;
    id<MTLSamplerState> sampler = nil;
    std::uint32_t frame = 0;
    double lastTime = 0;

    Resources(const Resources&) = delete;
    Resources& operator=(const Resources&) = delete;
    ~Resources() {
        [asset release];
        [sampler release];
        for (auto texture : images) [texture release];
    }

    // Decode PNG and create immutable resources on the compiler thread.
    bool load(id<MTLDevice> device, const juce::String& url) {
        if (passes == 1 && url.isEmpty()) return true;
        auto* desc = [[[MTLSamplerDescriptor alloc] init] autorelease];
        desc.minFilter = desc.magFilter = MTLSamplerMinMagFilterLinear;
        desc.sAddressMode = desc.tAddressMode = MTLSamplerAddressModeClampToEdge;
        sampler = [device newSamplerStateWithDescriptor:desc];
        if (!sampler) return false;
        if (url.isEmpty()) return true;
        juce::MemoryOutputStream bytes;
        if (!juce::Base64::convertFromBase64(bytes, url.fromFirstOccurrenceOf(",", false, false))) return false;
        const auto image = juce::ImageFileFormat::loadFrom(bytes.getData(), bytes.getDataSize());
        if (image.isNull()) return false;
        const auto w = image.getWidth(), h = image.getHeight();
        auto* texture = [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:MTLPixelFormatRGBA8Unorm
            width:w height:h mipmapped:NO];
        texture.usage = MTLTextureUsageShaderRead;
        asset = [device newTextureWithDescriptor:texture];
        if (!asset) return false;
        juce::Image::BitmapData pixels(image, juce::Image::BitmapData::readOnly);
        std::vector<std::uint8_t> rgba(size_t(w) * h * 4);
        auto* dest = rgba.data();
        for (int y = 0; y < h; ++y)
            for (int x = 0; x < w; ++x) {
                auto c = pixels.getPixelColour(x, y);
                *dest++ = c.getRed();
                *dest++ = c.getGreen();
                *dest++ = c.getBlue();
                *dest++ = c.getAlpha();
            }
        [asset replaceRegion:MTLRegionMake2D(0, 0, w, h) mipmapLevel:0
            withBytes:rgba.data() bytesPerRow:w * 4];
        return true;
    }

    bool resize(id<MTLDevice> device, NSUInteger w, NSUInteger h) {
        if (passes == 1 || (images[0].width == w && images[0].height == h)) return true;
        auto* desc = [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:MTLPixelFormatRGBA16Float
            width:w height:h mipmapped:NO];
        desc.usage = MTLTextureUsageRenderTarget | MTLTextureUsageShaderRead;
        desc.storageMode = MTLStorageModePrivate;
        for (unsigned i = 0; i < passes; ++i) {
            [images[i] release];
            images[i] = [device newTextureWithDescriptor:desc];
            if (!images[i]) return false;
        }
        frame = 0;
        return true;
    }

    static MTLRenderPassDescriptor* clear(id<MTLTexture> target) {
        auto* pass = [MTLRenderPassDescriptor renderPassDescriptor];
        auto* colour = pass.colorAttachments[0];
        colour.texture = target;
        colour.loadAction = MTLLoadActionClear;
        colour.clearColor = MTLClearColorMake(0, 0, 0, 0);
        colour.storeAction = MTLStoreActionStore;
        return pass;
    }

    bool encode(id<MTLCommandBuffer> buffer, const Pipeline& pipeline,
                id<MTLBuffer> uniforms, id<MTLTexture> display, double time) {
        if (!resize(pipeline.device, display.width, display.height)) return false;
        const auto previous = images[1 - (frame & 1)];
        if (passes > 1 && frame == 0) {
            auto init = [buffer renderCommandEncoderWithDescriptor:clear(previous)];
            if (!init) return false;
            [init endEncoding];
        }
        auto source = previous;
        const auto dt = frame ? float(std::clamp(time - lastTime, 0., .1)) : 0.f;
        for (unsigned i = 0; i < passes; ++i) {
            const bool finalPass = i + 1 == passes;
            auto target = finalPass ? display : images[i ? i + 1 : frame & 1];
            auto render = [buffer renderCommandEncoderWithDescriptor:clear(target)];
            if (!render) return false;
            [render setRenderPipelineState:finalPass ? pipeline.state : pipeline.feedback];
            [render setFragmentBuffer:uniforms offset:0 atIndex:0];
            if (passes > 1) {
                const PassInfo metadata {i, passes, frame, dt};
                [render setFragmentBytes:&metadata length:sizeof(metadata) atIndex:1];
                [render setFragmentTexture:previous atIndex:2];
                [render setFragmentTexture:source atIndex:3];
            }
            if (sampler) [render setFragmentSamplerState:sampler atIndex:4];
            if (asset) [render setFragmentTexture:asset atIndex:5];
            [render drawPrimitives:MTLPrimitiveTypeTriangle vertexStart:0 vertexCount:3];
            [render endEncoding];
            source = target;
        }
        ++frame;
        lastTime = time;
        return true;
    }
};

// A command buffer retains all resources until completion. No completion
// handler calls back into an editor or a plugin image that may have unloaded.
struct Slot final {
    id<MTLTexture> texture = nil;
    id<MTLBuffer> uniforms = nil, pixels = nil;
    id<MTLCommandBuffer> command = nil;
    NSUInteger width = 0, height = 0, stride = 0;
    std::uint64_t serial = 0;

    Slot() = default;
    Slot(const Slot&) = delete;
    Slot& operator=(const Slot&) = delete;
    ~Slot() { [command release]; [texture release]; [uniforms release]; [pixels release]; }

    bool prepare(id<MTLDevice> device, NSUInteger w, NSUInteger h) {
        if (!uniforms)
            uniforms = [device newBufferWithLength:sizeof(Uniforms) options:MTLResourceStorageModeShared];
        if (width != w || height != h) {
            [texture release];
            [pixels release];
            width = w;
            height = h;
            stride = (width * 4 + 255) & ~NSUInteger(255);
            auto* desc = [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:MTLPixelFormatBGRA8Unorm
                width:width height:height mipmapped:NO];
            desc.usage = MTLTextureUsageRenderTarget;
            desc.storageMode = MTLStorageModePrivate;
            texture = [device newTextureWithDescriptor:desc];
            pixels = [device newBufferWithLength:stride * height options:MTLResourceStorageModeShared];
        }
        return uniforms && pixels && texture;
    }

    bool submit(id<MTLCommandQueue> queue, const Pipeline& pipeline, Resources& resources, double time) {
        auto buffer = [queue commandBuffer];
        if (!resources.encode(buffer, pipeline, uniforms, texture, time)) return false;
        auto blit = [buffer blitCommandEncoder];
        if (!blit) return false;
        [blit copyFromTexture:texture sourceSlice:0 sourceLevel:0
            sourceOrigin:MTLOriginMake(0, 0, 0) sourceSize:MTLSizeMake(width, height, 1)
            toBuffer:pixels destinationOffset:0 destinationBytesPerRow:stride
            destinationBytesPerImage:stride * height];
        [blit endEncoding];
        command = [buffer retain];
        [buffer commit];
        return true;
    }

    void copyTo(juce::Image& image) const {
        static_assert(JUCE_LITTLE_ENDIAN && sizeof(juce::PixelARGB) == 4);
        if (image.getWidth() != int(width) || image.getHeight() != int(height))
            image = juce::Image(juce::Image::ARGB, int(width), int(height), false, juce::SoftwareImageType());
        juce::Image::BitmapData dest(image, juce::Image::BitmapData::writeOnly);
        const auto* src = static_cast<const std::uint8_t*>(pixels.contents);
        for (NSUInteger y = 0; y < height; ++y)
            std::memcpy(dest.getLinePointer(int(y)), src + y * stride, width * 4);
    }
};

} // namespace mud::host::shader

namespace mud::host {

class NativeShader final : private juce::Thread {
public:
    explicit NativeShader(const juce::String& text, const juce::var& node = {})
        : juce::Thread("MUD Metal compiler"), source(text.toStdString()), image(node["image"].toString()),
          scale(node.getProperty("scale", 1.)), period(1000. / double(node.getProperty("fps", 30))),
          resources(unsigned(int(node.getProperty("passes", 1)))) {
        if (!startThread(Priority::low)) failed = true;
    }

    ~NativeShader() override {
        // A host can unload this binary immediately after closing its editor.
        // Join the compiler only. GPU work has no plugin-owned callbacks.
        stopThread(-1);
        [queue release];
    }

    // Called only on visible editor ticks. Poll completion before submitting,
    // so a slow GPU leaves the last image in place without blocking the UI.
    template <class Controls>
    bool tick(double width, double height, const Controls& controls, const AnalysisFrame& frame,
              double rehearsalTime = -1.0, const std::array<float, 64>& custom = {}) {
        // Only the offline renderer requests a fixed timestamp. It needs
        // this exact frame before encoding the resulting image.
        const bool offline = rehearsalTime >= 0.0;
        if (offline) waitForThreadToExit(-1);
        if (!ready.load(std::memory_order_acquire) || failed || width <= 0 || height <= 0) return false;
        @autoreleasepool {
            shader::Slot* spare = nullptr;
            shader::Slot* newest = nullptr;
            for (auto& slot : slots) {
                if (slot.command) {
                    if (offline) [slot.command waitUntilCompleted];
                    const auto status = slot.command.status;
                    if (status == MTLCommandBufferStatusError) {
                        failed = true;
                        return false;
                    }
                    if (status != MTLCommandBufferStatusCompleted) continue;
                    [slot.command release];
                    slot.command = nil;
                    if (slot.serial > displayed && (!newest || slot.serial > newest->serial)) newest = &slot;
                }
                if (!spare) spare = &slot;
            }
            if (newest) {
                newest->copyTo(bitmap);
                displayed = newest->serial;
            }
            const double now = juce::Time::getMillisecondCounterHiRes();
            // Preserve fractional deadlines over timer jitter. Drop backlog
            // after a stall instead of submitting bursts on recovery.
            if (spare && (offline || now + 1.0 >= nextFrame)) {
                if (submitted == 0) start = now;
                nextFrame = (now - nextFrame >= period ? now : nextFrame) + period;
                const auto [w, h] = shader::extent(width * scale, height * scale);
                if (spare->prepare(pipeline.device, w, h)) {
                    auto& u = *new (spare->uniforms.contents) shader::Uniforms{};
                    const double time = offline ? rehearsalTime : (now - start) * 0.001;
                    shader::pack(u, w, h, time, controls, frame, custom);
                    spare->serial = ++submitted;
                    failed = !spare->submit(queue, pipeline, resources, time);
                    if (offline && !failed) {
                        [spare->command waitUntilCompleted];
                        failed = spare->command.status != MTLCommandBufferStatusCompleted;
                        [spare->command release];
                        spare->command = nil;
                        if (!failed) {
                            spare->copyTo(bitmap);
                            displayed = spare->serial;
                        }
                        return !failed;
                    }
                } else failed = true;
            }
            return newest != nullptr;
        }
    }

    void draw(juce::Graphics& g, juce::Rectangle<float> bounds) const {
        if (bitmap.isNull()) return;
        g.setOpacity(1.f);
        g.drawImage(bitmap, bounds);
    }

private:
    void run() override {
        @autoreleasepool {
            if (!pipeline.compile(source) || !resources.load(pipeline.device, image)) return;
            queue = [pipeline.device newCommandQueue];
            if (queue) ready.store(true, std::memory_order_release);
        }
    }

    const std::string source;
    const juce::String image;
    const double scale, period;
    shader::Pipeline pipeline;
    shader::Resources resources;
    id<MTLCommandQueue> queue = nil;
    std::atomic<bool> ready { false };
    bool failed = false;
    double start = 0, nextFrame = 0;
    std::uint64_t submitted = 0, displayed = 0;
    std::array<shader::Slot, 3> slots;
    juce::Image bitmap;
};

} // namespace mud::host
#endif
