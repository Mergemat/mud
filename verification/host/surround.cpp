// Pass the absolute path to Wide.vst3 to the mud-surround-qa target.
// Each input has a unique impulse and border value so leaking state,
// missing channels and a bypass delay mismatch all fail the same test.
#include <juce_audio_processors_headless/juce_audio_processors_headless.h>
#include <iostream>

using namespace juce;

int main(int argc, char** argv) {
    if (argc!=2 && argc!=3) return 2;
    ScopedJuceInitialiser_GUI init;
    VST3PluginFormatHeadless vst;
    OwnedArray<PluginDescription> found;
    vst.findAllTypesForFile(found, argv[1]);
    if (found.isEmpty()) return 3;
    for (const auto& ch : {AudioChannelSet::mono(), AudioChannelSet::stereo(),
             AudioChannelSet::quadraphonic(), AudioChannelSet::create5point1(),
             AudioChannelSet::create7point1(), AudioChannelSet::create7point1point4()}) {
        String err;
        auto processor = vst.createInstanceFromDescription(*found[0], 48000, 128, err);
        if (!processor) { std::cerr << err; return 4; }
        std::cout << ch.getDescription() << " " << std::flush;
        AudioProcessor::BusesLayout layout {{ch}, {ch}};
        if (!processor->setBusesLayout(layout)) return 5;
        processor->prepareToPlay(48000, 128);
        if (processor->getLatencySamples() != 1) return 6;
        AudioBuffer<float> buf(ch.size(), 128);
        MidiBuffer midi;
        for (int chunk=0; chunk<5; ++chunk) {
            const bool bypass = chunk==2 || chunk==3;
            buf.clear();
            for (int c=0; c<ch.size(); ++c) {
                buf.setSample(c, c+4, .25f);
                buf.setSample(c, 127, float(c+1+chunk)/32.f);
            }
            if (bypass) processor->processBlockBypassed(buf, midi);
            else processor->processBlock(buf, midi);
            for (int c=0; c<ch.size(); ++c) {
                for (int i=0; i<128; ++i) {
                    const float prior = (i==0 && chunk>0) ? float(c+chunk)/32.f : (i==c+5 ? .25f : 0.f);
                    const float expected = prior * (bypass ? 1.f : .5f);
                    if (buf.getSample(c,i) != expected) {
                        std::cerr << "block " << chunk << " channel " << c << " frame " << i
                                  << " expected " << expected << " got " << buf.getSample(c,i) << "\n";
                        return 7;
                    }
                }
            }
        }
        std::cout << "passed\n";
        processor->releaseResources();
    }
    if (argc==2) return 0;

    // Stems.vst3 deliberately reverses both auxiliary buses. The first
    // output can alias the first key before the second output reads it.
    found.clear();
    vst.findAllTypesForFile(found,argv[2]);
    if (found.isEmpty()) return 8;
    for (int mask=1;mask<=3;++mask) {
        String err;
        auto processor=vst.createInstanceFromDescription(*found[0],48000,128,err);
        if (!processor) { std::cerr<<err; return 9; }
        const auto stereo=AudioChannelSet::stereo();
        const auto off=AudioChannelSet::disabled();
        AudioProcessor::BusesLayout layout{{stereo,stereo,stereo},
            {stereo,mask&1 ? stereo : off,mask&2 ? stereo : off}};
        if (!processor->setBusesLayout(layout)) return 10;
        processor->prepareToPlay(48000,128);
        AudioBuffer<float> buf(6,128);
        MidiBuffer midi;
        for (bool bypass:{false,true,false}) {
            for (int i=0;i<128;++i) for (int c=0;c<6;++c)
                buf.setSample(c,i,float(i+1+c*128)/2048.f);
            if (bypass) processor->processBlockBypassed(buf,midi);
            else processor->processBlock(buf,midi);
            for (int i=0;i<128;++i) for (int c=0;c<2;++c) {
                const auto signal=[&](int ch){return float(i+1+ch*128)/2048.f;};
                if (buf.getSample(c,i)!=signal(c)+(bypass?0.f:signal(5-c))) return 11;
                int channel=2+c;
                for (int bus=0;bus<2;++bus) {
                    if (!(mask & (1<<bus))) continue;
                    const auto expected=bypass ? 0.f : signal(4-2*bus+c);
                    if (buf.getSample(channel,i)!=expected) {
                        std::cerr<<"mask "<<mask<<" channel "<<channel<<" frame "<<i
                                 <<" expected "<<expected<<" got "<<buf.getSample(channel,i)<<"\n";
                        return 12;
                    }
                    channel+=2;
                }
            }
        }
        processor->releaseResources();
        std::cout<<"Stems mask "<<mask<<" passed\n";
    }
}
