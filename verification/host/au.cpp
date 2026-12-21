// Compile with clang++ -std=c++17 -framework CoreFoundation -framework AudioToolbox.
// Supply the Curves.component/Contents/MacOS/Curves executable.
#include <AudioToolbox/AudioToolbox.h>
#include <dlfcn.h>
#ifdef NDEBUG
#undef NDEBUG
#endif
#include <cassert>
#include <cstdio>
#include <algorithm>
#include <cmath>
static OSStatus source(void*,AudioUnitRenderActionFlags*,const AudioTimeStamp*,UInt32,UInt32 n,AudioBufferList* io) {
    for (UInt32 i=0;i<io->mNumberBuffers;++i)
        std::fill_n(static_cast<float*>(io->mBuffers[i].mData),n,1.f);
    return noErr;
}
int main(int argc,char** argv) {
    assert(argc==2);
    auto lib=dlopen(argv[1],RTLD_NOW|RTLD_LOCAL);
    assert(lib);
    auto factory=reinterpret_cast<AudioComponentFactoryFunction>(dlsym(lib,"MudAXrc1AUFactory"));
    assert(factory);
    AudioComponentDescription desc{kAudioUnitType_Effect,'Xrc1','MudA',0,0};
    auto local=AudioComponentRegister(&desc,CFSTR("MUD: Curves"),256,factory);
    AudioUnit unit{};
    assert(local && !AudioComponentInstanceNew(local,&unit));
    AURenderCallbackStruct input{source,nullptr};
    assert(!AudioUnitSetProperty(unit,kAudioUnitProperty_SetRenderCallback,kAudioUnitScope_Input,0,&input,sizeof(input)));
    assert(!AudioUnitInitialize(unit));
    AudioUnitParameterID id;
    UInt32 bytes=sizeof(id);
    assert(!AudioUnitGetProperty(unit,kAudioUnitProperty_ParameterList,kAudioUnitScope_Global,0,&id,&bytes));
    AudioUnitParameterInfo info{};
    bytes=sizeof(info);
    assert(!AudioUnitGetProperty(unit,kAudioUnitProperty_ParameterInfo,kAudioUnitScope_Global,id,&info,&bytes));
    assert(info.flags & kAudioUnitParameterFlag_CanRamp);
    float left[512],right[512];
    struct Buffers { UInt32 count; AudioBuffer data[2]; } io{2,{{1,sizeof(left),left},{1,sizeof(right),right}}};
    AudioTimeStamp time{};
    time.mFlags=kAudioTimeStampSampleTimeValid;
    for (int n:{32,128,512}) {
        AudioUnitParameterEvent points[3]{};
        for (auto& e:points) { e.parameter=id; e.scope=kAudioUnitScope_Global; }
        for (int i=0;i<2;++i) {
            auto& e=points[i];
            e.eventType=kParameterEvent_Ramped;
            e.eventValues.ramp.startBufferOffset=i*n/2;
            e.eventValues.ramp.durationInFrames=n/2;
            e.eventValues.ramp.startValue=float(i==0);
            e.eventValues.ramp.endValue=float(i==1);
        }
        points[2].eventType=kParameterEvent_Immediate;
        points[2].eventValues.immediate.bufferOffset=n-3;
        points[2].eventValues.immediate.value=.25f;
        assert(!AudioUnitScheduleParameters(unit,points,3));
        for (int block=0;block<2;++block) {
            AudioUnitRenderActionFlags flags=0;
            for(auto& ch:io.data) ch.mDataByteSize=n*sizeof(float);
            assert(!AudioUnitRender(unit,&flags,&time,0,n,reinterpret_cast<AudioBufferList*>(&io)));
            for (auto c:{left,right}) for (int i=0;i<n;++i) {
                const auto expected=block || i>=n-3 ? .25f : std::abs(1.f-2.f*i/n);
                if (!std::isfinite(c[i]) || std::abs(c[i]-expected)>1e-6) {
                    std::fprintf(stderr,"block %d frame %d of %d expected %g got %g\n",block,i,n,expected,c[i]);
                    return 1;
                }
            }
            time.mSampleTime+=n;
        }
        std::printf("%d frames: AU ramp, timestamped step and subsequent block passed\n",n);
    }
    AudioUnitUninitialize(unit);
    AudioComponentInstanceDispose(unit);
}
