// Runtime checks for the storage and threadgroup ABI emitted by Naga.
#import <Foundation/Foundation.h>
#import <Metal/Metal.h>
#include <cstring>
#include <iostream>
#include <string>

int main(int argc, const char** argv) {
    @autoreleasepool {
        if (argc != 3) return 2;
        const std::string name(argv[1]);
        const bool shared = name == "Workgroup";
        const bool views = name == "Views";
        const bool arithmetic = name == "Arithmetic";
        if (!shared && !views && !arithmetic && name != "Pointers") return 2;

        const unsigned width = 16;
        unsigned result[width] = {};
        float input[] = {1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16};
        unsigned length = sizeof(result);
        auto device = MTLCreateSystemDefaultDevice();
        NSError* error = nil;
        auto source = [NSString stringWithContentsOfFile:@(argv[2]) encoding:NSUTF8StringEncoding error:&error];
        auto library = source ? [device newLibraryWithSource:source options:nil error:&error] : nil;
        if (!library) { NSLog(@"%@", error); return 1; }
        auto function = [library newFunctionWithName:@"main_"];
        auto pipeline = function ? [device newComputePipelineStateWithFunction:function error:&error] : nil;
        if (!pipeline) { NSLog(@"%@", error); return 1; }
        auto data = [device newBufferWithLength:length options:MTLResourceStorageModeShared];
        std::memcpy(data.contents, views ? (void*)input : (void*)result, length);
        auto queue = [device newCommandQueue];
        auto command = [queue commandBuffer];
        auto encoder = [command computeCommandEncoder];
        [encoder setComputePipelineState:pipeline];
        [encoder setBuffer:data offset:0 atIndex:0];
        [encoder setBytes:&length length:sizeof(length) atIndex:30];
        if (shared) [encoder setThreadgroupMemoryLength:length atIndex:0];
        if (arithmetic) {
            [encoder setThreadgroupMemoryLength:16 atIndex:0];
            [encoder setThreadgroupMemoryLength:16 atIndex:1];
        }
        [encoder dispatchThreadgroups:MTLSizeMake(views ? 5 : 1,1,1)
                threadsPerThreadgroup:MTLSizeMake(shared ? width : 1,1,1)];
        [encoder endEncoding];
        [command commit];
        [command waitUntilCompleted];
        if (command.status != MTLCommandBufferStatusCompleted) { NSLog(@"%@", command.error); return 1; }

        if (arithmetic) {
            int expected[] = {37, 71, 77, -5, (-2147483647-1), -6, 0, -1, 0, 1, 71, 0, 12, 4, -9, 0};
            std::memcpy(result, expected, length);
        } else if (views) {
            float expected[] = {2, 3, 1, 5, 6, 7, 5, 9, 10, 11, 9, 13, 14, 15, 13, 17};
            std::memcpy(result, expected, length);
        } else if (shared) {
            for (unsigned i = 0; i < width; ++i) result[i] = width - i;
        } else {
            result[0] = 1;
        }
        if (std::memcmp(result, data.contents, length) != 0) {
            std::cerr << "GPU readback failed for " << name << '\n';
            return 1;
        }
        std::cout << "GPU readback passed for " << name << '\n';
        return 0;
    }
}
