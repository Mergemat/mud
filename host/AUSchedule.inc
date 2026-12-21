// Included inside JUCE's AUv2 wrapper. AU schedule calls deliver immediate
// points and explicit ramps for the next render. Never allocate for them.
bool CanScheduleParameters() const override { return true; }
std::array<::mud::host::ScheduledPoint,4096> mudPoints {};
size_t mudCount=0;

OSStatus ScheduleParameter(const AudioUnitParameterEvent* events, UInt32 count) override {
    if (count>mudPoints.size()-mudCount || (count && !events)) return kAudio_ParamError;
    for (UInt32 i=0; i<count; ++i) {
        const auto& e=events[i];
        auto* param=getParameterForAUParameterID(e.parameter);
        if (!param || e.scope!=kAudioUnitScope_Global || e.element!=0) return kAudioUnitErr_InvalidParameter;
        const float scale=getMaximumParameterValue(param);
        auto& pt=mudPoints[mudCount+i];
        pt.id=param->getParameterIndex();
        pt.order=int(mudCount+i);
        if (e.eventType==kParameterEvent_Immediate) {
            pt.start=e.eventValues.immediate.bufferOffset;
            pt.length=0;
            pt.from=pt.to=e.eventValues.immediate.value/scale;
        } else if (e.eventType==kParameterEvent_Ramped && !param->isDiscrete()) {
            const auto& ramp=e.eventValues.ramp;
            pt.start=ramp.startBufferOffset;
            pt.length=ramp.durationInFrames;
            pt.from=ramp.startValue/scale;
            pt.to=ramp.endValue/scale;
        } else return kAudio_ParamError;
        if (!std::isfinite(pt.from) || !std::isfinite(pt.to)) return kAudio_ParamError;
    }
    mudCount+=count;
    return noErr;
}

void mudRender(UInt32 nFrames) {
    if (!mudCount) {
        processBlock(audioBuffer.getBuffer(nFrames),midiEvents);
        return;
    }
    std::sort(mudPoints.begin(),mudPoints.begin()+mudCount,[](const auto& a,const auto& b) {
        if (a.id!=b.id) return a.id<b.id;
        if (a.start!=b.start) return a.start<b.start;
        return a.order<b.order;
    });
    ::mud::host::QueueLifetime scopedQueues{*juceFilter};
    for (size_t i=0; i<mudCount;) {
        const auto first=i;
        auto& pt=mudPoints[i++];
        while (i<mudCount && mudPoints[i].id==pt.id) ++i;
        ::mud::host::attach(*juceFilter,pt.id,&pt,int(i-first),nullptr);
    }
    processBlock(audioBuffer.getBuffer(nFrames),midiEvents);
    for (size_t i=0; i<mudCount; ++i) {
        const auto& pt=mudPoints[i];
        if (pt.start>=nFrames || (i+1<mudCount && mudPoints[i+1].id==pt.id && mudPoints[i+1].start<nFrames)) continue;
        auto* param=juceFilter->getParameters()[pt.id];
        const auto v=pt.at(nFrames);
        if (param->getValue()!=v) {
            inParameterChangedCallback=true;
            param->setValueNotifyingHost(v);
        }
    }
    mudCount=0;
}
