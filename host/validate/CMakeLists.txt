cmake_minimum_required(VERSION 3.22)
project(WaveValidate LANGUAGES C CXX OBJC OBJCXX)
set(JUCE_MODULES_ONLY ON CACHE BOOL "" FORCE)
add_subdirectory("${JUCE_DIR}" juce EXCLUDE_FROM_ALL)
add_executable(wave-probe Probe.cpp)
target_compile_features(wave-probe PRIVATE cxx_std_17)
option(WAVE_PROBE_EDITOR "Host a packaged editor in a private WebKit surface" OFF)
target_compile_definitions(wave-probe PRIVATE
    WAVE_PROBE_EDITOR=$<BOOL:${WAVE_PROBE_EDITOR}>
    JUCE_PLUGINHOST_AU=1 JUCE_PLUGINHOST_VST3=1 JUCE_USE_CURL=0
    JUCE_WEB_BROWSER=0 JUCE_USE_FLAC=0 JUCE_USE_OGGVORBIS=0)
target_link_libraries(wave-probe PRIVATE juce::juce_audio_formats)
if(WAVE_PROBE_EDITOR)
    target_sources(wave-probe PRIVATE Editor.mm)
    target_link_libraries(wave-probe PRIVATE
        juce::juce_audio_processors "-framework WebKit" "-framework CoreAudioKit")
else()
    target_link_libraries(wave-probe PRIVATE juce::juce_audio_processors_headless)
endif()
