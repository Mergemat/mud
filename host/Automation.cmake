# JUCE 8 passes only the final automation point to AudioProcessor. Preserve
# the queues at the format boundary. Only the build-local copy is changed.
# Fail configuration on upstream drift instead of silently losing automation.
set(client "${JUCE_MODULES_DIR}/juce_audio_plugin_client/juce_audio_plugin_client_VST3")
set_property(DIRECTORY APPEND PROPERTY CMAKE_CONFIGURE_DEPENDS "${client}.cpp")
file(READ "${client}.cpp" wrapper)
function(mud_hook token replacement)
    string(FIND "${wrapper}" "${token}" position)
    if(position EQUAL -1)
        message(FATAL_ERROR "Incompatible JUCE automation API in ${client}")
    endif()
    string(REPLACE "${token}" "${replacement}" wrapper "${wrapper}")
    set(wrapper "${wrapper}" PARENT_SCOPE)
endfunction()
mud_hook("if (data.inputParameterChanges != nullptr)" [=[
::mud::host::QueueLifetime mudQueues{ getPluginInstance() };
        if (data.inputParameterChanges != nullptr)]=])
mud_hook("setValueAndNotifyIfChanged (*param, (float) change->value);" [=[
{
    ::mud::host::attach(getPluginInstance(),param->getParameterIndex(),paramQueue,numPoints,
        [](void* ptr,int index,int& frame,double& value) noexcept {
            Steinberg::int32 offset=0;
            const auto result=static_cast<Vst::IParamValueQueue*>(ptr)->getPoint(index,offset,value);
            frame=int(offset);
            return result==kResultTrue;
        });
    setValueAndNotifyIfChanged (*param, (float) change->value);
}]=])
set(extension cpp)
if(APPLE)
    set(extension mm)
endif()
set_source_files_properties("${client}.${extension}" PROPERTIES HEADER_FILE_ONLY TRUE)
set(source "${CMAKE_CURRENT_BINARY_DIR}/MUD_VST3.${extension}")
file(CONFIGURE OUTPUT "${source}" CONTENT "#include \"Automation.hpp\"\n@wrapper@" @ONLY)
target_sources(MUDProduct_VST3 PRIVATE "${source}")
target_include_directories(MUDProduct_VST3 PRIVATE "${CMAKE_CURRENT_LIST_DIR}")

if(TARGET MUDProduct_AU)
    set(client "${JUCE_MODULES_DIR}/juce_audio_plugin_client/juce_audio_plugin_client_AU_1.mm")
    set_property(DIRECTORY APPEND PROPERTY CMAKE_CONFIGURE_DEPENDS "${client}")
    file(READ "${client}" wrapper)
    mud_hook("bool CanScheduleParameters() const override          { return false; }" "#include \"AUSchedule.inc\"")
    mud_hook("outParameterInfo.minValue = 0.0f;" [=[
        if (!param->isDiscrete()) outParameterInfo.flags |= kAudioUnitParameterFlag_CanRamp;
        outParameterInfo.minValue = 0.0f;]=])
    mud_hook("auto value = inValue / getMaximumParameterValue (param);" [=[
        if (inBufferOffsetInFrames>0) {
            AudioUnitParameterEvent e{};
            e.scope=inScope;
            e.element=inElement;
            e.parameter=inID;
            e.eventType=kParameterEvent_Immediate;
            e.eventValues.immediate.bufferOffset=inBufferOffsetInFrames;
            e.eventValues.immediate.value=inValue;
            return ScheduleParameter(&e,1);
        }
        auto value = inValue / getMaximumParameterValue (param);]=])
    mud_hook("MusicDeviceBase::Cleanup();" "mudCount=0; MusicDeviceBase::Cleanup();")
    mud_hook("return MusicDeviceBase::Reset (inScope, inElement);" "mudCount=0; return MusicDeviceBase::Reset (inScope, inElement);")
    mud_hook("processBlock (audioBuffer.getBuffer (nFrames), midiEvents);" "mudRender(nFrames);")
    set_source_files_properties("${client}" PROPERTIES HEADER_FILE_ONLY TRUE)
    set(source "${CMAKE_CURRENT_BINARY_DIR}/MUD_AU.mm")
    file(CONFIGURE OUTPUT "${source}" CONTENT "#include \"Automation.hpp\"\n@wrapper@" @ONLY)
    target_sources(MUDProduct_AU PRIVATE "${source}")
    target_include_directories(MUDProduct_AU PRIVATE "${CMAKE_CURRENT_LIST_DIR}" "${JUCE_MODULES_DIR}/juce_audio_plugin_client")
endif()
