// Runtime checks for the storage and threadgroup ABI emitted by Naga.
#import <Foundation/Foundation.h>
#import <Metal/Metal.h>
#include <dispatch/dispatch.h>
#include <cstring>
#include <iostream>
#include <string>
#include <vector>

namespace {

struct Case {
    std::string name;
    std::string path;
    bool shared = false;
    bool views = false;
    bool arithmetic = false;
};

bool parseCase(const char* nameArg, const char* pathArg, Case& out) {
    out.name = nameArg;
    out.path = pathArg;
    out.shared = out.name == "Workgroup";
    out.views = out.name == "Views";
    out.arithmetic = out.name == "Arithmetic";
    return out.shared || out.views || out.arithmetic || out.name == "Pointers";
}

} // namespace

int main(int argc, const char** argv) {
    @autoreleasepool {
        if (argc < 3 || ((argc - 1) % 2) != 0) return 2;
        const size_t count = static_cast<size_t>((argc - 1) / 2);
        std::vector<Case> cases(count);
        for (size_t i = 0; i < count; ++i) {
            if (!parseCase(argv[1 + i * 2], argv[2 + i * 2], cases[i])) return 2;
        }

        id<MTLDevice> device = MTLCreateSystemDefaultDevice();
        if (!device) {
            std::cerr << "No Metal device available\n";
            return 1;
        }
        id<MTLCommandQueue> queue = [device newCommandQueue];
        if (!queue) {
            std::cerr << "Could not create Metal command queue\n";
            return 1;
        }

        std::vector<id<MTLComputePipelineState>> pipelines(count, nil);
        std::vector<NSError*> compileErrors(count, nil);
        const auto compileOne = [&](size_t i) {
            NSError* error = nil;
            auto source = [NSString stringWithContentsOfFile:@(cases[i].path.c_str())
                                                    encoding:NSUTF8StringEncoding
                                                       error:&error];
            auto library = source ? [device newLibraryWithSource:source options:nil error:&error] : nil;
            if (!library) {
                compileErrors[i] = error;
                return;
            }
            auto function = [library newFunctionWithName:@"main_"];
            auto pipeline = function ? [device newComputePipelineStateWithFunction:function error:&error] : nil;
            if (!pipeline) {
                compileErrors[i] = error;
                return;
            }
            pipelines[i] = pipeline;
        };

        if (count == 1) {
            compileOne(0);
        } else {
            auto* pipelinesPtr = pipelines.data();
            auto* errorsPtr = compileErrors.data();
            const auto* casesPtr = cases.data();
            dispatch_apply(count, dispatch_get_global_queue(QOS_CLASS_USER_INITIATED, 0), ^(size_t i) {
                @autoreleasepool {
                    NSError* error = nil;
                    auto source = [NSString stringWithContentsOfFile:@(casesPtr[i].path.c_str())
                                                            encoding:NSUTF8StringEncoding
                                                               error:&error];
                    auto library = source ? [device newLibraryWithSource:source options:nil error:&error] : nil;
                    if (!library) {
                        errorsPtr[i] = error;
                        return;
                    }
                    auto function = [library newFunctionWithName:@"main_"];
                    auto pipeline = function ? [device newComputePipelineStateWithFunction:function error:&error] : nil;
                    if (!pipeline) {
                        errorsPtr[i] = error;
                        return;
                    }
                    pipelinesPtr[i] = pipeline;
                }
            });
        }

        for (size_t i = 0; i < count; ++i) {
            if (!pipelines[i]) {
                NSLog(@"%@", compileErrors[i]);
                return 1;
            }
        }

        const unsigned width = 16;
        const unsigned length = width * sizeof(unsigned);
        const float input[] = {1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16};
        const unsigned zeros[width] = {};

        std::vector<id<MTLBuffer>> buffers(count, nil);
        std::vector<id<MTLCommandBuffer>> commands(count, nil);
        for (size_t i = 0; i < count; ++i) {
            const auto& c = cases[i];
            auto data = [device newBufferWithLength:length options:MTLResourceStorageModeShared];
            std::memcpy(data.contents, c.views ? (const void*)input : (const void*)zeros, length);
            auto command = [queue commandBuffer];
            auto encoder = [command computeCommandEncoder];
            [encoder setComputePipelineState:pipelines[i]];
            [encoder setBuffer:data offset:0 atIndex:0];
            [encoder setBytes:&length length:sizeof(length) atIndex:30];
            if (c.shared) [encoder setThreadgroupMemoryLength:length atIndex:0];
            if (c.arithmetic) {
                [encoder setThreadgroupMemoryLength:16 atIndex:0];
                [encoder setThreadgroupMemoryLength:16 atIndex:1];
            }
            [encoder dispatchThreadgroups:MTLSizeMake(c.views ? 5 : 1, 1, 1)
                    threadsPerThreadgroup:MTLSizeMake(c.shared ? width : 1, 1, 1)];
            [encoder endEncoding];
            [command commit];
            buffers[i] = data;
            commands[i] = command;
        }

        for (size_t i = 0; i < count; ++i) {
            const auto& c = cases[i];
            [commands[i] waitUntilCompleted];
            if (commands[i].status != MTLCommandBufferStatusCompleted) {
                NSLog(@"%@", commands[i].error);
                return 1;
            }
            unsigned result[width] = {};
            if (c.arithmetic) {
                int expected[] = {37, 71, 77, -5, (-2147483647-1), -6, 0, -1, 0, 1, 71, 0, 12, 4, -9, 0};
                std::memcpy(result, expected, length);
            } else if (c.views) {
                float expected[] = {2, 3, 1, 5, 6, 7, 5, 9, 10, 11, 9, 13, 14, 15, 13, 17};
                std::memcpy(result, expected, length);
            } else if (c.shared) {
                for (unsigned k = 0; k < width; ++k) result[k] = width - k;
            } else {
                result[0] = 1;
            }
            if (std::memcmp(result, buffers[i].contents, length) != 0) {
                std::cerr << "GPU readback failed for " << c.name << '\n';
                return 1;
            }
            std::cout << "GPU readback passed for " << c.name << '\n';
        }
        return 0;
    }
}
