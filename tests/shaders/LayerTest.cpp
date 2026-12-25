// Exercise the actual editor worker, including PNG decoding, compute dispatch,
// eight fragment passes, parameter automation, feedback history and resize.
#include <juce_graphics/juce_graphics.h>
#if JUCE_MAC
 #include "NativeShader.hpp"
#else
 #include "VulkanShader.hpp"
#endif
#include <iostream>

// Poll alternate mailbox slots at different rates, then reset the stream.
// A skipped revision must be reconstructed without copying unrelated samples.
static bool checkAnalysis() {
    using namespace mud::host;
    auto queue = std::make_unique<SpectrumQueue>();
    auto stream = std::make_unique<AnalysisStream<0>>();
    auto slot = std::make_unique<AnalysisFrame>();
    stream->configure(false, true, false);
    queue->listen(true);
    slot->samples[0][0] = 0.75f;
    for (int i=0;i<12;++i) {
        if (i==0 || i==8) queue->prepare(48000);
        std::array<float,2048> input {};
        input[113] = 0.5f;
        queue->process(input.data(),nullptr,int(input.size()),[]{});
        if (!stream->update(*queue, i*40.)) return false;
        if (i%3==1) continue;
        const auto& src=stream->frame();
        slot->publishFrom(src,false,true,false);
        if (slot->samples[0][0]!=0.75f || src.samples[0][0]!=0.f ||
            !slot->live || std::abs(slot->outputLevels.peak+6.0206f)>0.001f) return false;
        for (int x=0;x<AnalysisFrame::columns;++x)
            for (int y=0;y<AnalysisFrame::rows;++y)
                if (slot->history(x,y)!=src.history(x,y)) return false;
    }
    // Output-only analysis must neither compute input bins nor overwrite
    // the other spectra in a reused mailbox slot.
    stream->configure(shader::Output,false,false);
    queue->prepare(48000);
    std::array<float,4096> input {};
    input[2048] = 1.f;
    queue->process(input.data(),nullptr,int(input.size()),[]{});
    if (!stream->update(*queue, 600.)) return false;
    const auto& output = stream->frame();
    slot->input[10] = -15.f;
    slot->delta[10] = 15.f;
    slot->publishFrom(output,shader::Output,false,false);
    return output.input[10] == AnalysisLevels::floorDb && slot->output[10] > AnalysisLevels::floorDb
        && slot->input[10] == -15.f && slot->delta[10] == 15.f;
}

int main(int argc, char** argv) {
    if (!checkAnalysis()) { std::cerr << "Analysis history mismatch\n"; return 1; }
    if (argc != 2) return 2;
    auto scene = juce::JSON::parse(juce::File(argv[1]));
    const auto& node = scene["nodes"][0];
    struct Control {
        float value;
        float getValue() const { return value; }
    } drive { 0.5f };
    std::array<Control*, 1> controls { &drive };
    mud::host::AnalysisFrame audio {};
   #if JUCE_MAC
    constexpr auto code = "source";
   #else
    constexpr auto code = "spirv";
   #endif
    // A second editor must work without shader source. Its first frame
    // must see zeroed history despite reusing the first editor's pipelines.
    auto cache = std::make_shared<mud::host::ShaderProgram>();
    for (int open = 0; open < 2; ++open) {
        drive.value = 0.5f;
        mud::host::NativeShader shader(open ? juce::String() : node[code].toString(), node, cache);
        for (int i = 0; i < 9; ++i) {
            const int width = i >= 4 && i < 8 ? 32 : 16;
            const int previousRed = i % 4 == 0 ? 0 : i == 1 ? 64 : 128;
            const int height = 16;
            if (i) drive.value = 1.0f;
            if (!shader.tick(width, height, controls, audio, i / 60.0)) {
                std::cerr << "GPU frame failed\n";
                return 1;
            }
            juce::Image img(juce::Image::ARGB, width, height, true, juce::SoftwareImageType());
            juce::Graphics g(img);
            shader.draw(g, {0, 0, float(width), float(height)});
            const auto color = img.getPixelAt(7, 7);
            std::cout << "frame " << i << " " << color.toString() << "\n";
            if (color.getAlpha() != 255 || std::abs(int(color.getRed()) - (i ? 128 : 64)) > 1
                || std::abs(int(color.getGreen()) - previousRed) > 1
                || std::abs(int(color.getBlue()) - 175) > 1) return 1;
        }
    }
}
