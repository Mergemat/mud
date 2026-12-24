#include <juce_audio_processors_headless/juce_audio_processors_headless.h>
#include <cmath>
#include <iostream>

using namespace juce;

static bool validate(const String& path, const String& name) {
    VST3PluginFormatHeadless format;
    OwnedArray<PluginDescription> descriptions;
    format.findAllTypesForFile(descriptions, path);
    if (descriptions.size() != 1 || descriptions[0]->name != name) {
        std::cerr << "Expected one VST3 named " << name << " in " << path << '\n';
        return false;
    }
    String error;
    auto plugin = format.createInstanceFromDescription(*descriptions[0], 48000, 512, error);
    if (!plugin) {
        std::cerr << error << '\n';
        return false;
    }
    MemoryBlock state;
    plugin->getStateInformation(state);
    plugin->setStateInformation(state.getData(), static_cast<int>(state.getSize()));
    for (double rate : {44100.0, 48000.0, 96000.0}) {
        plugin->prepareToPlay(rate, 512);
        for (int frames : {1, 31, 128, 511, 512}) {
            AudioBuffer<float> block(std::max(plugin->getTotalNumInputChannels(),
                                             plugin->getTotalNumOutputChannels()), frames);
            block.clear();
            MidiBuffer midi;
            if (plugin->acceptsMidi()) midi.addEvent(MidiMessage::noteOn(1, 60, 0.5f), 0);
            for (int ch = 0; ch < plugin->getTotalNumInputChannels(); ++ch)
                block.setSample(ch, 0, 0.25f);
            plugin->processBlock(block, midi);
            for (int ch = 0; ch < plugin->getTotalNumOutputChannels(); ++ch)
                for (int i = 0; i < frames; ++i)
                    if (!std::isfinite(block.getSample(ch, i))) {
                        std::cerr << "Non-finite output at " << rate << " Hz\n";
                        return false;
                    }
        }
        plugin->releaseResources();
    }
    return true;
}

int main(int argc, char** argv) {
    ScopedJuceInitialiser_GUI juce;
    return argc == 3 && validate(argv[1], argv[2]) ? 0 : 1;
}
