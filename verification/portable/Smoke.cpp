// Load the packaged VST3 in a separate host and compare against its bare kernel.
#include <juce_audio_processors/juce_audio_processors.h>
#include "kernel.hpp"
#include <iostream>
#include <stdexcept>

using namespace juce;
static void require(bool condition, const String& message) {
    if (!condition) throw std::runtime_error(message.toStdString());
}

static void showEditor(AudioProcessor& effect, Component& parent) {
    std::unique_ptr<AudioProcessorEditor> editor(effect.createEditorIfNeeded());
    require(editor && editor->getWidth() && editor->getHeight(), "missing editor");
    parent.setSize(editor->getWidth(), editor->getHeight());
    parent.addAndMakeVisible(editor.get());
    MessageManager::getInstance()->runDispatchLoopUntil(150);
    require(editor->isShowing(), "editor failed to open");
    effect.editorBeingDeleted(editor.get());
}

int main(int argc, char** argv) try {
    ScopedJuceInitialiser_GUI gui;
    require(argc == 3, "expected VST3 bundle and effect name");
    VST3PluginFormat format;
    OwnedArray<PluginDescription> found;
    format.findAllTypesForFile(found, String::fromUTF8(argv[1]));
    require(found.size() == 1 && found[0]->name == argv[2], "wrong VST3 descriptor");
    constexpr int rate = 48000, block = 128;
    String error;
    auto effect = format.createInstanceFromDescription(*found[0], rate, block, error);
    require(effect != nullptr, error);
    effect->disableNonMainBuses();
    effect->prepareToPlay(rate, block);
    require(effect->getTotalNumInputChannels() == 2 && effect->getTotalNumOutputChannels() == 2,
            "expected stereo main buses");
    require(effect->getLatencySamples() == mud::Kernel::latencySamples, "latency mismatch");
    auto reference = std::make_unique<mud::Kernel>();
    reference->prepare(rate);
    MidiBuffer midi;
    AudioBuffer<float> input(2, block), expected(2, block);
    float peakError = 0;
    for (int j = 0; j < 188; ++j) {
        for (int c = 0; c < 2; ++c)
            for (int i = 0; i < block; ++i)
                input.setSample(c, i, float(0.21 * std::sin((j * block + i) * (0.09 + c * 0.04))));
        expected.makeCopyOf(input);
        reference->process(expected.getWritePointer(0), expected.getWritePointer(1), block, nullptr);
        effect->processBlock(input, midi);
        for (int c = 0; c < 2; ++c)
            for (int i = 0; i < block; ++i) {
                const auto delta = std::abs(input.getSample(c, i) - expected.getSample(c, i));
                require(std::isfinite(delta), "nonfinite output");
                peakError = std::max(peakError, delta);
            }
    }
    require(!reference->faults && peakError < 0.00003f, "output disagrees with kernel");
    Component parent;
    parent.setSize(640, 480);
    parent.addToDesktop(ComponentPeer::windowIsTemporary);
    parent.setVisible(true);
    showEditor(*effect, parent);
    showEditor(*effect, parent);
    effect->releaseResources();
    std::cout << argv[2] << " processed 24064 stereo frames, max_abs " << peakError
              << ", editor opened twice\n";
    return 0;
} catch (const std::exception& e) {
    std::cerr << e.what() << '\n';
    return 1;
}
