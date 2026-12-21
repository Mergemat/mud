#pragma once
#if MUD_PROBE_EDITOR
 #include <juce_audio_processors/juce_audio_processors.h>
#else
 #include <juce_audio_processors_headless/juce_audio_processors_headless.h>
#endif
#include <chrono>
#include <cmath>
#include <stdexcept>

namespace mud::probe {
using namespace juce;
using Buffer = juce::AudioBuffer<float>;
using Clock = std::chrono::steady_clock;
constexpr int rate = 48000, frames = rate / 2, block = 128;

double elapsed(Clock::time_point start);
void require(bool ok, const String& reason);
Buffer readWav(const String& path, int expected = frames);
void checkBypass(AudioPluginInstance& instance, bool enabled, bool set);
void renderRange(AudioPluginInstance& instance, Buffer& audio, int start, int end, MidiBuffer* initial=nullptr);

struct Error {
    double peak = 0, rms = 0;
    int frame = 0, channel = 0;
    Error(const Buffer& output, const Buffer& reference, bool exact);
};

int run();
#if MUD_PROBE_EDITOR
void attachSample(AudioPluginInstance&,const var&);
void rehearse(AudioPluginInstance&, const var& job, DynamicObject& result);
void inspectEditor(AudioPluginInstance&, AudioProcessorParameter*, const var& job,
                   const Buffer& input, DynamicObject& result);
#endif
} // namespace mud::probe
