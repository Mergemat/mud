// Time the whole serial graph, including the packaged AU or VST3 adapters.
// No GUI, audio device, artificial waits, disk access or per-plugin timers
// in the measured interval. Retain every output sample for later comparison.
#pragma once
#include <mach/mach_time.h>
#include <time.h>
#include <fstream>

static void measureChain(const File& directory, const var& job, DynamicObject& results)
{
    const int rate = job["rate"], frames = job["frames"], block = job["block"];
    const int lanes = job["lanes"], expected = job["expected_latency"];
    const auto* stages = job["chain"].getArray();
    check(stages && !stages->isEmpty() && rate > 0 && block > 0 && lanes >= 1 && lanes <= 16
          && expected >= 0 && frames > rate && frames % block == 0, "Invalid chain job");

    TempoSource transport{double(job["bpm"])};
    VST3PluginFormatHeadless vst;
    AudioUnitPluginFormatHeadless au;
    const bool isAU = (*stages)[0]["target"].toString().startsWith("AudioUnit:");
    AudioPluginFormat& format = isAU ? static_cast<AudioPluginFormat&>(au) : vst;
    std::vector<PluginDescription> descriptions;
    for (auto& stage : *stages)
        descriptions.push_back(discover(format, stage));

    struct Track {
        Audio audio;
        MidiBuffer midi;
        std::vector<std::unique_ptr<AudioPluginInstance>> plugins;
    };
    std::vector<Track> tracks(lanes);
    const auto stereo = AudioChannelSet::stereo();
    for (int k = 0; k < lanes; ++k)
    {
        auto& track = tracks[k];
        track.audio = readWav(directory.getChildFile("input-" + String(k) + ".wav"), rate, frames);
        int latency = 0;
        for (int j = 0; j < stages->size(); ++j)
        {
            const auto& stage = (*stages)[j];
            String error;
            auto plugin = format.createInstanceFromDescription(descriptions[j], rate, block, error);
            check(plugin != nullptr, "Instantiation failed: " + error);
            check(isLoaded(stage["binary"].toString()), "Unexpected loaded binary");
            check(plugin->setBusesLayout({{stereo}, {stereo}}), "Stereo layout rejected");
            plugin->setProcessingPrecision(AudioProcessor::singlePrecision);
            plugin->setPlayHead(&transport);
            plugin->prepareToPlay(rate, block);
            check(plugin->getLatencySamples() == int(stage["latency"]), "Stage latency mismatch");
            latency += plugin->getLatencySamples();
            track.plugins.push_back(std::move(plugin));
        }
        check(latency == expected, "Chain latency mismatch");
    }

    struct Timing { uint64_t wall, cpu; };
    std::vector<Timing> times(frames / block);
    mach_timebase_info_data_t scale;
    mach_timebase_info(&scale);
    const auto ns = double(scale.numer) / scale.denom;
    {
        ScopedNoDenormals flush;
        for (int pos = 0; pos < frames; pos += block)
        {
            transport.state.setTimeInSamples(pos);
            transport.state.setTimeInSeconds(double(pos) / rate);
            const auto cpu = clock_gettime_nsec_np(CLOCK_THREAD_CPUTIME_ID);
            const auto start = mach_absolute_time();
            for (auto& track : tracks)
            {
                Audio slice(track.audio.getArrayOfWritePointers(), 2, pos, block);
                for (auto& plugin : track.plugins)
                    plugin->processBlock(slice, track.midi);
            }
            const auto stop = mach_absolute_time();
            const auto end = clock_gettime_nsec_np(CLOCK_THREAD_CPUTIME_ID);
            times[pos / block] = {uint64_t(std::llround((stop - start) * ns)), end - cpu};
        }
    }

    double worst = 0;
    for (int k = 0; k < lanes; ++k)
    {
        auto& track = tracks[k];
        for (auto& plugin : track.plugins) plugin->releaseResources();
        const auto reference = readWav(directory.getChildFile("final-" + String(k) + ".wav"), rate, frames);
        const auto error = Error(reference, track.audio);
        check(reference.getMagnitude(0, frames) > 0.01f, "Silent reference");
        check(error.peak <= 1e-5, "Mismatch in track " + String(k) + " at " + String(error.frame)
              + " of " + String(error.peak, 10));
        worst = std::max(worst, error.peak);
    }
    std::ofstream stream(directory.getChildFile("durations.csv").getFullPathName().toStdString());
    for (auto t : times) stream << t.wall << ',' << t.cpu << '\n';
    stream.close();
    check(!stream.fail(), "Could not save callback measurements");
    results.setProperty("format", format.getName());
    results.setProperty("instances", stages->size() * lanes);
    results.setProperty("frames", frames);
    results.setProperty("samples", int64_t(frames) * lanes * 2);
    results.setProperty("max_abs", worst);
    results.setProperty("ok", true);
}
