// Optional external benchmark adapter. This file builds against a separate
// checkout of https://github.com/x42/fat1.lv2 at 96b3da42673b8bb270e49acc6727ee7f9d53a20d.
// Input and output are native-endian mono float32 at 48 kHz. No external DSP
// code is linked into MUD or its plugins.
#include <cstdio>
#include <cstring>
#include "retuner.h"

int main(int argc, char** argv) {
    if (argc != 2) return 1;
    const bool fast = std::strcmp(argv[1], "fast") == 0;
    if (!fast && std::strcmp(argv[1], "default") != 0) return 1;
    LV2AT::Retuner processor(48000);
    processor.set_fastmode(fast);
    processor.set_refpitch(440);
    processor.set_notebias(.5f);
    processor.set_corrfilt(fast ? .02f : .1f);
    processor.set_corrgain(1);
    processor.set_corroffs(0);
    processor.set_notemask(4095);
    for (int i=0; i<12; ++i) processor.set_notescale(i,0);
    float input[64], output[64];
    while (auto n=std::fread(input,sizeof(float),64,stdin)) {
        processor.process(static_cast<int>(n),input,output);
        if (std::fwrite(output,sizeof(float),n,stdout)!=n) return 2;
    }
    return std::ferror(stdin) || std::fflush(stdout) ? 2 : 0;
}
