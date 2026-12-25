#pragma once
#if defined(MUD_SHADER) || defined(MUD_CHECK_SHADER)

#import <Metal/Metal.h>
#include <cstdint>
#include <string>
#include <vector>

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
    id<MTLLibrary> library = nil;
    std::string error;

    Pipeline() = default;
    Pipeline(const Pipeline&) = delete;
    Pipeline& operator=(const Pipeline&) = delete;
    ~Pipeline() { [library release]; [state release]; [feedback release]; [device release]; }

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
        library = [device newLibraryWithSource:text options:nil error:&problem];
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
#include "ShaderPlan.hpp"
#include "ShaderImage.hpp"
#import <IOSurface/IOSurface.h>
#include <juce_graphics/juce_graphics.h>
#include <cstring>
#include <new>
#include <vector>

namespace mud::host::shader {

// The queue serialises submissions. The first pass stores one frame of
// simulation state. Any subsequent HDR passes use separate scratch images.
// Only the display texture and readback data need a ring of in-flight slots.
struct Resources final {
    Plan plan;
    std::array<id<MTLTexture>, 4> images {};
    id<MTLTexture> asset = nil;
    id<MTLSamplerState> sampler = nil;
    std::vector<id<MTLTexture>> textures;
    std::vector<id<MTLBuffer>> storage;
    std::vector<id<MTLComputePipelineState>> kernels;
    std::vector<NSUInteger> offsets;
    NSUInteger length = sizeof(Uniforms);
    std::uint32_t frame = 0;
    double lastTime = 0;
    bool clearStorage = false;

    Resources() = default;
    Resources(const Resources&) = delete;
    Resources& operator=(const Resources&) = delete;
    ~Resources() {
        [asset release];
        [sampler release];
        resetFrameState();
        for (auto texture : textures) [texture release];
        for (auto kernel : kernels) [kernel release];
    }

    // Compiled pipelines and input textures survive editor close. In-flight
    // Metal commands retain their own resources until the GPU is done.
    void resetFrameState() {
        for (auto& image : images) { [image release]; image = nil; }
        for (auto& buffer : storage) { [buffer release]; buffer = nil; }
        clearStorage = false;
        frame = 0;
        lastTime = 0;
    }

    bool allocateStorage(id<MTLDevice> device) {
        for (size_t i = 0; i < storage.size(); ++i) {
            const auto& r = plan.resources[i];
            if (r.kind != Resource::Buffer) continue;
            if (r.bytes > device.maxBufferLength) return false;
            storage[i] = [device newBufferWithLength:r.bytes options:MTLResourceStorageModePrivate];
            if (!storage[i]) return false;
            clearStorage = true;
        }
        return true;
    }

    static id<MTLTexture> upload(id<MTLDevice> device, PixelData& pixels) {
        auto* desc = [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:MTLPixelFormatRGBA8Unorm
            width:pixels.width height:pixels.height mipmapped:NO];
        desc.usage = MTLTextureUsageShaderRead;
        auto texture = [device newTextureWithDescriptor:desc];
        [texture replaceRegion:MTLRegionMake2D(0, 0, pixels.width, pixels.height) mipmapLevel:0
            withBytes:pixels.rgba.data() bytesPerRow:pixels.width * 4];
        std::vector<uint8_t>().swap(pixels.rgba);
        return texture;
    }

    bool load(const Pipeline& pipeline, const juce::var& node) {
        if (!readPlan(plan, node)) return false;
        auto device = pipeline.device;
        if (plan.needsSampler()) {
            auto* desc = [[[MTLSamplerDescriptor alloc] init] autorelease];
            desc.minFilter = desc.magFilter = MTLSamplerMinMagFilterLinear;
            desc.sAddressMode = desc.tAddressMode = MTLSamplerAddressModeClampToEdge;
            sampler = [device newSamplerStateWithDescriptor:desc];
            if (!sampler) return false;
        }
        if (plan.asset.width && !(asset = upload(device, plan.asset))) return false;
        textures.resize(plan.resources.size());
        storage.resize(plan.resources.size());
        offsets.resize(plan.resources.size());
        for (size_t i = 0; i < plan.resources.size(); ++i) {
            auto& r = plan.resources[i];
            if (r.kind == Resource::Uniform) {
                length = (length + 255) & ~NSUInteger(255);
                offsets[i] = length;
                length += (NSUInteger(r.bytes) + 15) & ~NSUInteger(15);
            } else if (r.kind == Resource::Texture) {
                if (!(textures[i] = upload(device, r.image))) return false;
            }
        }
        for (const auto& step : plan.kernels) {
            auto name = [NSString stringWithUTF8String:step.metal.c_str()];
            auto fn = [[pipeline.library newFunctionWithName:name] autorelease];
            if (!fn) return false;
            auto kernel = [device newComputePipelineStateWithFunction:fn error:nullptr];
            if (!kernel) return false;
            kernels.push_back(kernel);
            const auto& t = step.threads;
            if (uint64_t(t[0]) * t[1] * t[2] > kernel.maxTotalThreadsPerThreadgroup) return false;
        }
        return length <= device.maxBufferLength;
    }

    void update(id<MTLBuffer> block, const std::vector<float>& params) const {
        for (size_t i = 0; i < plan.resources.size(); ++i) {
            const auto& r = plan.resources[i];
            if (r.kind == Resource::Uniform)
                r.update(static_cast<uint8_t*>(block.contents) + offsets[i], params);
        }
    }

    // A serial encoder orders dependent dispatches and keeps bindings live.
    bool compute(id<MTLCommandBuffer> buffer, id<MTLBuffer> uniforms, id<MTLTexture> previous,
                 NSUInteger w, NSUInteger h, float dt) const {
        if (kernels.empty()) return true;
        auto enc = [buffer computeCommandEncoder];
        if (!enc) return false;
        [enc setBuffer:uniforms offset:0 atIndex:0];
        if (plan.passes > 1) {
            const PassInfo metadata {0, plan.passes, frame, dt};
            [enc setBytes:&metadata length:sizeof(metadata) atIndex:1];
            [enc setTexture:previous atIndex:2];
            [enc setTexture:previous atIndex:3];
        }
        if (sampler) [enc setSamplerState:sampler atIndex:4];
        if (asset) [enc setTexture:asset atIndex:5];
        if (!plan.sizes.empty()) [enc setBytes:plan.sizes.data() length:4*plan.sizes.size() atIndex:30];
        for (size_t i = 0; i < plan.resources.size(); ++i) {
            const auto& r = plan.resources[i];
            if (!(r.stages & 2)) continue;
            switch (r.kind) {
                case Resource::Uniform: [enc setBuffer:uniforms offset:offsets[i] atIndex:r.slot]; break;
                case Resource::Buffer: [enc setBuffer:storage[i] offset:0 atIndex:r.slot]; break;
                case Resource::Texture: [enc setTexture:textures[i] atIndex:r.slot]; break;
                case Resource::Sampler: [enc setSamplerState:sampler atIndex:r.slot]; break;
            }
        }
        for (size_t j = 0; j < kernels.size(); ++j) {
            [enc setComputePipelineState:kernels[j]];
            const auto& step = plan.kernels[j];
            for (size_t i = 0; i < step.shared.size(); ++i)
                [enc setThreadgroupMemoryLength:step.shared[i] atIndex:i];
            const auto g = step.grid(unsigned(w), unsigned(h));
            const auto& t = step.threads;
            [enc dispatchThreadgroups:MTLSizeMake(g[0], g[1], g[2])
                 threadsPerThreadgroup:MTLSizeMake(t[0], t[1], t[2])];
        }
        [enc endEncoding];
        return true;
    }

    bool resize(id<MTLDevice> device, NSUInteger w, NSUInteger h) {
        if (plan.passes == 1 || (images[0].width == w && images[0].height == h)) return true;
        auto* desc = [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:MTLPixelFormatRGBA16Float
            width:w height:h mipmapped:NO];
        desc.usage = MTLTextureUsageRenderTarget | MTLTextureUsageShaderRead;
        desc.storageMode = MTLStorageModePrivate;
        for (unsigned i = 0; i < plan.surfaces(); ++i) {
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
        if (clearStorage) {
            auto clearBuffers = [buffer blitCommandEncoder];
            if (!clearBuffers) return false;
            for (auto b : storage) if (b) [clearBuffers fillBuffer:b range:NSMakeRange(0,b.length) value:0];
            [clearBuffers endEncoding];
            clearStorage = false;
        }
        const auto passes = plan.passes;
        const auto previous = images[1 - (frame & 1)];
        if (passes > 1 && frame == 0) {
            auto init = [buffer renderCommandEncoderWithDescriptor:clear(previous)];
            if (!init) return false;
            [init endEncoding];
        }
        auto source = previous;
        const auto dt = frame ? float(std::clamp(time - lastTime, 0., .1)) : 0.f;
        if (!compute(buffer, uniforms, previous, display.width, display.height, dt)) return false;
        for (unsigned i = 0; i < passes; ++i) {
            const bool finalPass = i + 1 == passes;
            auto target = finalPass ? display : images[Plan::output(i, frame & 1)];
            auto pass = clear(target);
            if (!plan.discard) pass.colorAttachments[0].loadAction = MTLLoadActionDontCare;
            auto render = [buffer renderCommandEncoderWithDescriptor:pass];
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
            if (!plan.sizes.empty()) [render setFragmentBytes:plan.sizes.data() length:4*plan.sizes.size() atIndex:30];
            for (size_t index = 0; index < plan.resources.size(); ++index) {
                const auto& r = plan.resources[index];
                if (!(r.stages & 1)) continue;
                switch (r.kind) {
                    case Resource::Uniform: [render setFragmentBuffer:uniforms offset:offsets[index] atIndex:r.slot]; break;
                    case Resource::Buffer: [render setFragmentBuffer:storage[index] offset:0 atIndex:r.slot]; break;
                    case Resource::Texture: [render setFragmentTexture:textures[index] atIndex:r.slot]; break;
                    case Resource::Sampler: [render setFragmentSamplerState:sampler atIndex:r.slot]; break;
                }
            }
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
    juce::Image image;
    bool direct = false;
    std::uint64_t serial = 0;

    Slot() = default;
    Slot(const Slot&) = delete;
    Slot& operator=(const Slot&) = delete;
    ~Slot() { [command release]; [texture release]; [uniforms release]; [pixels release]; }

    bool prepare(id<MTLDevice> device, NSUInteger w, NSUInteger h, NSUInteger length) {
        if (!uniforms) {
            uniforms = [device newBufferWithLength:length options:MTLResourceStorageModeShared];
            if (!uniforms) return false;
            new (uniforms.contents) Uniforms{};
        }
        if (width != w || height != h) {
            [texture release];
            [pixels release];
            pixels = nil;
            texture = nil;
            image = {};
            width = w;
            height = h;
            stride = (width * 4 + 255) & ~NSUInteger(255);
            auto* desc = [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:MTLPixelFormatBGRA8Unorm
                width:width height:height mipmapped:NO];
            desc.usage = MTLTextureUsageRenderTarget;
            // On unified memory render directly into an IOSurface. Discrete
            // devices can still blit to a mapped staging buffer without a CPU copy.
            if (@available(macOS 10.15, *)) {
                if (device.hasUnifiedMemory) {
                    auto surface = IOSurfaceCreate((CFDictionaryRef)@{
                        (id)kIOSurfaceWidth:@(width), (id)kIOSurfaceHeight:@(height),
                        (id)kIOSurfaceBytesPerElement:@4, (id)kIOSurfaceBytesPerRow:@(stride),
                        (id)kIOSurfacePixelFormat:@(0x42475241u) });
                    if (surface) {
                        desc.storageMode = MTLStorageModeShared;
                        texture = [device newTextureWithDescriptor:desc iosurface:surface plane:0];
                        CFRelease(surface);
                    }
                }
            }
            direct = texture!=nil;
            if (!direct) {
                desc.storageMode = MTLStorageModePrivate;
                texture = [device newTextureWithDescriptor:desc];
                pixels = [device newBufferWithLength:stride * height options:MTLResourceStorageModeShared];
            }
            if (!texture || (!direct && !pixels)) return false;
            void* data = direct ? IOSurfaceGetBaseAddress(texture.iosurface) : pixels.contents;
            if (!data) return false;
            id backing = direct ? (id)texture : (id)pixels;
            std::shared_ptr<void> owner([backing retain], [](void* p){ [(id)p release]; });
            image = juce::Image(*new ShaderImage(std::move(owner), data, int(stride), int(w), int(h)));
        }
        return uniforms && image.isValid();
    }

    bool submit(id<MTLCommandQueue> queue, const Pipeline& pipeline, Resources& resources, double time) {
        auto buffer = [queue commandBuffer];
        if (!resources.encode(buffer, pipeline, uniforms, texture, time)) return false;
        if (!direct) {
            auto blit = [buffer blitCommandEncoder];
            if (!blit) return false;
            [blit copyFromTexture:texture sourceSlice:0 sourceLevel:0
                sourceOrigin:MTLOriginMake(0, 0, 0) sourceSize:MTLSizeMake(width, height, 1)
                toBuffer:pixels destinationOffset:0 destinationBytesPerRow:stride
                destinationBytesPerImage:stride * height];
            [blit endEncoding];
        }
        command = [buffer retain];
        [buffer commit];
        return true;
    }

};

} // namespace mud::host::shader

namespace mud::host {

struct ShaderProgram {
    shader::Pipeline pipeline;
    shader::Resources resources;
    bool compiled = false;
};

class NativeShader final : private juce::Thread {
public:
    NativeShader(const juce::String& text, const juce::var& node, std::shared_ptr<ShaderProgram> program)
        : juce::Thread("MUD Metal compiler"), cached(std::move(program)),
          pipeline(cached->pipeline), resources(cached->resources),
          source(cached->compiled ? std::string{} : text.toStdString()), config(node),
          scale(node.getProperty("scale", 1.)), period(1000. / double(node.getProperty("fps", 30))) {
        if (!startThread(Priority::low)) failed = true;
    }

    ~NativeShader() override {
        // A host can unload this binary immediately after closing its editor.
        // Join the compiler only. GPU work has no plugin-owned callbacks.
        stopThread(-1);
        resources.resetFrameState();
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

            }
            if (newest) {
                bitmap = newest->image;
                displayed = newest->serial;
            }
            for (auto& slot : slots) {
                if (!slot.command && slot.image.getReferenceCount() <= 1) { spare = &slot; break; }
            }
            const double now = juce::Time::getMillisecondCounterHiRes();
            // Preserve fractional deadlines over timer jitter. Drop backlog
            // after a stall instead of submitting bursts on recovery.
            if (spare && (offline || now + 1.0 >= nextFrame)) {
                if (submitted == 0) start = now;
                nextFrame = (now - nextFrame >= period ? now : nextFrame) + period;
                const auto [w, h] = shader::extent(width * scale, height * scale);
                if (spare->prepare(pipeline.device, w, h, resources.length)) {
                    auto& u = *static_cast<shader::Uniforms*>(spare->uniforms.contents);
                    const double time = offline ? rehearsalTime : (now - start) * 0.001;
                    shader::pack(u, w, h, time, controls, frame, custom, resources.plan.spectra);
                    if (!resources.plan.resources.empty()) {
                        shader::capture(params, controls);
                        resources.update(spare->uniforms, params);
                    }
                    spare->serial = ++submitted;
                    failed = !spare->submit(queue, pipeline, resources, time);
                    if (offline && !failed) {
                        [spare->command waitUntilCompleted];
                        failed = spare->command.status != MTLCommandBufferStatusCompleted;
                        [spare->command release];
                        spare->command = nil;
                        if (!failed) {
                            bitmap = spare->image;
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
            if (!cached->compiled) {
                if (!pipeline.compile(source) || !resources.load(pipeline, config)) return;
                cached->compiled = true;
            }
            if (!resources.allocateStorage(pipeline.device)) return;
            queue = [pipeline.device newCommandQueue];
            if (queue) ready.store(true, std::memory_order_release);
        }
    }

    std::shared_ptr<ShaderProgram> cached;
    shader::Pipeline& pipeline;
    shader::Resources& resources;
    const std::string source;
    const juce::var config;
    std::vector<float> params;
    const double scale, period;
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
