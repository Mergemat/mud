// Standalone macOS Metal WGSL/MSL shader compiler validator (no Xcode Metal toolchain required).
#import <Foundation/Foundation.h>
#import <Metal/Metal.h>
#include <dispatch/dispatch.h>
#include <fstream>
#include <iostream>
#include <iterator>
#include <string>
#include <vector>

namespace {

constexpr auto kMudMslPrefix = R"METAL(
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

constexpr auto kMudMslSuffix = R"METAL(
#line 1 "MUD.metal"
fragment float4 mudFragment(float4 pos [[position]], constant MUD& u [[buffer(0)]]) {
    float4 colour = saturate(mud(pos.xy / u.resolution, u));
    return float4(colour.rgb * colour.a, colour.a);
}
)METAL";

void checkModule(id<MTLDevice> device, const std::string& source, std::string& errorOut) {
    auto* text = [[[NSString alloc] initWithBytes:source.data() length:source.size()
        encoding:NSUTF8StringEncoding] autorelease];
    if (!text) {
        errorOut = "Expected UTF-8 Metal source";
        return;
    }
    NSError* error = nil;
    id<MTLLibrary> library = [device newLibraryWithSource:text options:nil error:&error];
    if (!library) {
        const auto* msg = error.localizedDescription.UTF8String;
        errorOut = msg ? msg : "Metal module compilation failed";
        return;
    }
    [library release];
}

void checkPipeline(id<MTLDevice> device, const std::string& source, std::string& errorOut) {
    const auto code = source.rfind("// MUD WGSL v1\n", 0) == 0
        ? source
        : std::string(kMudMslPrefix) + source + kMudMslSuffix;
    auto* text = [[[NSString alloc] initWithBytes:code.data() length:code.size()
        encoding:NSUTF8StringEncoding] autorelease];
    if (!text) {
        errorOut = "Expected UTF-8 Metal source";
        return;
    }
    NSError* problem = nil;
    id<MTLLibrary> library = [device newLibraryWithSource:text options:nil error:&problem];
    id<MTLRenderPipelineState> state = nil;
    id<MTLRenderPipelineState> feedback = nil;
    bool ok = false;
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
        ok = state && (!multipass || feedback);
    }
    [feedback release];
    [state release];
    [library release];
    if (!ok) {
        const auto* message = problem.localizedDescription.UTF8String;
        errorOut = message ? message : "Could not build the MUD Metal pipeline";
    }
}

} // namespace

int main(int argc, char** argv) {
    const bool module = argc >= 2 && std::string(argv[1]) == "--module";
    const int first = module ? 2 : 1;
    if (module && argc == 2) {
        std::cerr << "Usage: CheckShader [--module] [source.metal ...]\n";
        return 2;
    }
    std::vector<std::string> sources;
    if (argc == 1) {
        sources.emplace_back(std::istreambuf_iterator<char>{std::cin}, std::istreambuf_iterator<char>{});
        if (std::cin.bad()) return 2;
    } else {
        sources.reserve(static_cast<size_t>(argc - first));
        for (int i = first; i < argc; ++i) {
            std::ifstream file(argv[i], std::ios::binary);
            if (!file) {
                std::cerr << "Could not open " << argv[i] << '\n';
                return 2;
            }
            sources.emplace_back(std::istreambuf_iterator<char>{file}, std::istreambuf_iterator<char>{});
            if (file.bad()) return 2;
        }
    }
    @autoreleasepool {
        id<MTLDevice> device = MTLCreateSystemDefaultDevice();
        if (!device) return 3;
        std::vector<std::string> errors(sources.size());
        if (sources.size() == 1) {
            if (module) checkModule(device, sources[0], errors[0]);
            else checkPipeline(device, sources[0], errors[0]);
        } else {
            const auto* srcs = sources.data();
            auto* errs = errors.data();
            dispatch_apply(sources.size(), dispatch_get_global_queue(QOS_CLASS_USER_INITIATED, 0), ^(size_t i) {
                @autoreleasepool {
                    if (module) checkModule(device, srcs[i], errs[i]);
                    else checkPipeline(device, srcs[i], errs[i]);
                }
            });
        }
        [device release];
        int status = 0;
        for (const auto& e : errors) {
            if (!e.empty()) {
                std::cerr << e << '\n';
                status = 1;
            }
        }
        return status;
    }
}
