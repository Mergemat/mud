// Build Curves.mud, then pass its VST3 bundle path to this macOS probe.
// Compile with clang++ -std=c++17 -I"$VST3_SDK" -framework CoreFoundation
#include <CoreFoundation/CoreFoundation.h>
#include <pluginterfaces/vst/ivstaudioprocessor.h>
#include <pluginterfaces/vst/ivstparameterchanges.h>
#include <algorithm>
#ifdef NDEBUG
#undef NDEBUG
#endif
#include <cassert>
#include <cstdio>
#include <cstring>
#include <cmath>
#include <string>
using namespace Steinberg;
using namespace Steinberg::Vst;

struct Changes final : IParameterChanges, IParamValueQueue {
    int frames=0;
    tresult queryInterface(const TUID, void**) override { return kNoInterface; }
    uint32 addRef() override { return 1; }
    uint32 release() override { return 1; }
    int32 getParameterCount() override { return 1; }
    IParamValueQueue* getParameterData(int32) override { return this; }
    IParamValueQueue* addParameterData(const ParamID&,int32&) override { return nullptr; }
    ParamID getParameterId() override {
        ParamID id=0;
        for (char c : std::string("level")) id=id*31+c;
        return id & 0x7fffffff;
    }
    int32 getPointCount() override { return 3; }
    tresult getPoint(int32 i,int32& frame,double& value) override {
        frame=i==0 ? 0 : i==1 ? frames/2 : frames-1;
        value=i==1 ? 0. : 1.;
        return kResultTrue;
    }
    tresult addPoint(int32,double,int32&) override { return kNotImplemented; }
};

int main(int argc, char** argv) {
    assert(argc==2);
    auto url=CFURLCreateFromFileSystemRepresentation(nullptr,(const UInt8*)argv[1],std::strlen(argv[1]),true);
    auto bundle=CFBundleCreate(nullptr,url);
    assert(bundle && CFBundleLoadExecutable(bundle));
    auto enter=(bool(*)(CFBundleRef))CFBundleGetFunctionPointerForName(bundle,CFSTR("bundleEntry"));
    auto leave=(bool(*)())CFBundleGetFunctionPointerForName(bundle,CFSTR("bundleExit"));
    assert(enter && enter(bundle));
    auto factory=((IPluginFactory*(*)())CFBundleGetFunctionPointerForName(bundle,CFSTR("GetPluginFactory")))();
    PClassInfo info;
    assert(factory->getClassInfo(0,&info)==kResultOk);
    IComponent* component=nullptr;
    assert(factory->createInstance(info.cid,IComponent_iid,(void**)&component)==kResultOk);
    assert(component->initialize(nullptr)==kResultOk);
    IAudioProcessor* processor=nullptr;
    assert(component->queryInterface(IAudioProcessor_iid,(void**)&processor)==kResultOk);
    ProcessSetup setup{kRealtime,kSample32,512,48000};
    assert(processor->setupProcessing(setup)==kResultOk);
    component->activateBus(kAudio,kInput,0,true);
    component->activateBus(kAudio,kOutput,0,true);
    assert(component->setActive(true)==kResultOk);
    processor->setProcessing(true);
    float samples[2][512]{};
    float* channels[]={samples[0],samples[1]};
    AudioBusBuffers input,output;
    input.numChannels=output.numChannels=2;
    input.channelBuffers32=output.channelBuffers32=channels;
    Changes q;
    ProcessData data;
    data.numInputs=data.numOutputs=1;
    data.inputs=&input;
    data.outputs=&output;
    for (int n:{32,128,512}) {
        data.numSamples=q.frames=n;
        for (bool automated:{true,false}) {
            for(auto* c:channels) std::fill_n(c,n,1.f);
            data.inputParameterChanges=automated ? &q : nullptr;
            assert(processor->process(data)==kResultOk);
            for (auto* c:channels) for(int i=0;i<n;++i) {
                float expected=!automated ? 1.f : i<=n/2 ? 1.f-float(i)/(n/2) : float(i-n/2)/(n/2-1);
                if (std::abs(c[i]-expected)>1e-6 || !std::isfinite(c[i])) {
                    std::fprintf(stderr,"frame %d of %d expected %g got %g\n",i,n,expected,c[i]);
                    return 1;
                }
            }
        }
        std::printf("%d frames: stereo automation and subsequent block passed\n",n);
    }
    processor->setProcessing(false);
    component->setActive(false);
    processor->release();
    component->terminate();
    component->release();
    factory->release();
    leave();
    CFRelease(bundle);
    CFRelease(url);
}
