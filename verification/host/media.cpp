// Build the mud-media-qa target with MUD_MEDIA_DIR pointing to emitted Media code.
// Pass a fresh, writable temporary directory as the only argument.
#include "MUDHost.cpp"
#include <cstdio>
#include <cstdlib>
using namespace juce;
using namespace mud::host;
#define check(x) do { if (!(x)) { std::fprintf(stderr,"line %d: %s\n",__LINE__,#x); std::abort(); } } while (0)

int main(int argc, char** argv) {
    ScopedJuceInitialiser_GUI gui;
    check(argc==2);
    const File dir(String::fromUTF8(argv[1]));
    const auto wav=dir.getChildFile("long.wav");
    const auto folder=dir.getChildFile("Export");
    const auto moved=dir.getChildFile("Moved");
    check(!wav.exists() && !folder.exists() && !moved.exists());
    check(folder.createDirectory().wasOk());
    {
        std::unique_ptr<OutputStream> out=wav.createOutputStream();
        auto writer=WavAudioFormat().createWriterFor(out,AudioFormatWriterOptions{}
            .withSampleRate(48000).withNumChannels(1).withBitsPerSample(16));
        check(writer);
        AudioBuffer<float> data(1,32768);
        for (int i=0;i<32768;++i) data.setSample(0,i,float(i%256)/512.f);
        for (int i=0;i<734;++i) check(writer->writeFromAudioSampleBuffer(data,0,32768));
    }
    auto p=std::make_unique<Processor>();
    p->samples.restore(wav.getFullPathName());
    check(p->samples.description()=="long.wav");
    mud::Kernel kernel;
    kernel.prepare(48000);
    {
        SampleSlot::Block clip(p->samples,kernel,true);
        for (int i: {0,32767,32768,24000000,734*32768-1,512,17*32768,1}) {
            int start=0,n=0;
            auto& s=kernel.stream;
            check(s.state);
            const float* data=s.acquire(s.state,1,i,start,n);
            check(data && i>=start && i<start+n && std::abs(data[i-start]-float(i%256)/512.f)<.00004f);
            if (i==32768) check(start==32768-192 && n==32768+384);
            s.release(s.state);
        }
        // Four simultaneous grains at exact cache-length spacing. After
        // warming up, random access must work with waiting disabled.
        for (int pass=0;pass<16;++pass) {
            SampleSlot::Block access(p->samples,kernel,pass==0);
            for (int j=0;j<4;++j) {
                int first=0,n=0;
                auto& s=kernel.stream;
                const int pos=13000+16*32768*j;
                const auto* data=s.acquire(s.state,0,pos,first,n);
                check(data && std::abs(data[pos-first]-float(pos%256)/512.f)<.00004f);
                s.release(s.state);
            }
        }
    }
    {
        SampleSlot::Block live(p->samples,kernel,false);
        auto& stream=kernel.stream;
        check(stream.stride==2 && stream.base[0]==stream.base[1]);
        // A distant, never-requested page. The lower band is resident even
        // when the worker has not serviced the very first request.
        const int pos=500*32768+128;
        int start=0,n=0;
        check(!stream.acquire(stream.state,0,pos,start,n));
        check(std::abs(stream.base[0][pos/2]-.25f)<.00004f);
        // Force a slow disk for 128 frames, then restore full bandwidth.
        // A different constant in the upper layer makes the fade observable.
        const auto original=stream;
        float low[512],high[1024];
        std::fill_n(low,512,.25f);
        std::fill_n(high,1024,.75f);
        stream.base[0]=low;
        stream.acquire=[](void* ptr,int,int,int& begin,int& length) noexcept {
            begin=0; length=1024;
            return static_cast<const float*>(ptr);
        };
        stream.release=[](void*) noexcept {};
        float audio[440]{},gain=1;
        // Use a valid state pointer for both calls.
        stream.state=high;
        kernel.setStream(stream,1024,48000);
        auto loaded=stream.acquire;
        stream.acquire=[](void*,int,int,int&,int&) noexcept -> const float* {return nullptr;};
        kernel.process(audio,nullptr,128,&gain);
        stream.acquire=loaded;
        kernel.process(audio+128,nullptr,312,&gain);
        for (int i=16;i<440;++i)
            check(std::abs(audio[i]-(.25f+.5f*std::clamp((i-127)/240.f,0.f,1.f)))<.0001f);
        check(!kernel.faults);
        kernel.setStream(original,734*32768,48000);
    }
    p->set(0,.75);
    MemoryBlock state;
    p->getStateInformation(state);
    auto preset=folder.getChildFile("Example.mudpreset");
    check(Processor::savePreset(preset,state));
    check(Processor::savePreset(preset,state));
    check(folder.getNumberOfChildFiles(File::findFiles)==2);
    check(folder.moveFileTo(moved));
    p->samples.restore({});
    check(wav.deleteFile());
    p->set(0,0);
    check(p->openPreset(moved.getChildFile(preset.getFileName())));
    check(p->samples.reference()==moved.getChildFile("long.wav").getFullPathName());
    check(p->samples.description()=="long.wav" && p->read(0)==.75f);
    XmlElement old("MUDState");
    old.setAttribute("version",1);
    old.setAttribute("product",int(JucePlugin_PluginCode));
    AudioProcessor::copyXmlToBinary(old,state);
    p->setStateInformation(state.getData(),int(state.getSize()));
    check(p->read(0)==.5f && p->samples.reference().isEmpty());
    old.setAttribute("version",2);
    old.setAttribute("sampleFile","../outside.wav");
    AudioProcessor::copyXmlToBinary(old,state);
    check(!p->recall(state.getData(),int(state.getSize()),&preset));
    std::puts("Cold seek, recovery fade, long sample, page edges, moved preset, default migration and traversal checks passed");
}
