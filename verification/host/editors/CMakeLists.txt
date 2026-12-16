cmake_minimum_required(VERSION 3.22)
project(WaveEditorMeasurement LANGUAGES C CXX OBJC OBJCXX)
set(JUCE_MODULES_ONLY ON CACHE BOOL "" FORCE)
add_subdirectory("${JUCE_DIR}" juce EXCLUDE_FROM_ALL)

# Reuse Wave's product loader and isolation checks, never its DSP or editor.
set(HOST "${CMAKE_CURRENT_SOURCE_DIR}/../../../host")
add_executable(wave-editor-cpu Timing.mm "${HOST}/validate/Probe.cpp" "${HOST}/CallbackProbe.cpp")
target_include_directories(wave-editor-cpu PRIVATE "${HOST}/validate")
target_compile_features(wave-editor-cpu PRIVATE cxx_std_17)
target_compile_definitions(wave-editor-cpu PRIVATE
    WAVE_PROBE_EDITOR=1 JUCE_PLUGINHOST_AU=1 JUCE_PLUGINHOST_VST3=1 JUCE_USE_CURL=0
    JUCE_WEB_BROWSER=0 JUCE_USE_FLAC=0 JUCE_USE_OGGVORBIS=0)
target_link_libraries(wave-editor-cpu PRIVATE juce::juce_audio_processors juce::juce_audio_formats
    "-framework WebKit" "-framework CoreAudioKit")

# A separately loaded image provides a positive control for the allocation
# counter. Export only its entry point, as in a packaged Wave plugin.
add_library(allocation-control MODULE Control.cpp)
target_compile_features(allocation-control PRIVATE cxx_std_17)
target_link_options(allocation-control PRIVATE "LINKER:-exported_symbol,_exerciseAllocations")
