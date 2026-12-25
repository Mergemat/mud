// No JUCE or Xcode Metal toolchain required. Compile exactly the same
// fragment wrapper and render pipeline that the editor will use.
#define MUD_CHECK_SHADER 1
#include "NativeShader.hpp"
#include <fstream>
#include <iostream>
#include <iterator>

int main(int argc, char** argv) {
    const bool module = argc == 3 && std::string(argv[1]) == "--module";
    if (argc > 2 && !module) {
        std::cerr << "Usage: CheckShader [--module] [source.metal]\n";
        return 2;
    }
    std::ifstream file;
    if (argc >= 2) {
        file.open(argv[argc - 1], std::ios::binary);
        if (!file) {
            std::cerr << "Could not open " << argv[argc - 1] << '\n';
            return 2;
        }
    }
    auto& input = argc >= 2 ? file : std::cin;
    std::string code(std::istreambuf_iterator<char>{input}, {});
    if (input.bad()) return 2;
    @autoreleasepool {
        if (module) {
            id<MTLDevice> device = MTLCreateSystemDefaultDevice();
            if (!device) return 3;
            NSError* error = nil;
            id<MTLLibrary> library = [device newLibraryWithSource:@(code.c_str()) options:nil error:&error];
            [device release];
            if (!library) {
                std::cerr << error.localizedDescription.UTF8String << '\n';
                return 1;
            }
            [library release];
            return 0;
        }
        mud::host::shader::Pipeline pipeline;
        if (pipeline.compile(code)) return 0;
        std::cerr << pipeline.error << '\n';
        return pipeline.device ? 1 : 3;
    }
}
