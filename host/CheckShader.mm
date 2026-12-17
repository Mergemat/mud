// No JUCE or Xcode Metal toolchain required. Compile exactly the same
// fragment wrapper and render pipeline that the editor will use.
#define MUD_CHECK_SHADER 1
#include "NativeShader.hpp"
#include <fstream>
#include <iostream>
#include <iterator>

int main(int argc, char** argv) {
    if (argc > 2) {
        std::cerr << "Usage: CheckShader [source.metal]\n";
        return 2;
    }
    std::ifstream file;
    if (argc == 2) {
        file.open(argv[1], std::ios::binary);
        if (!file) {
            std::cerr << "Could not open " << argv[1] << '\n';
            return 2;
        }
    }
    auto& input = argc == 2 ? file : std::cin;
    std::string code(std::istreambuf_iterator<char>{input}, {});
    if (input.bad()) return 2;
    @autoreleasepool {
        mud::host::shader::Pipeline pipeline;
        if (pipeline.compile(code)) return 0;
        std::cerr << pipeline.error << '\n';
        return pipeline.device ? 1 : 3;
    }
}
