cmake_minimum_required(VERSION 3.22)
project(WaveHostQA LANGUAGES C CXX OBJCXX)

# The host needs neither juceaide nor any plug-in or editor sources.
set(JUCE_MODULES_ONLY ON CACHE BOOL "" FORCE)
add_subdirectory("${JUCE_DIR}" juce EXCLUDE_FROM_ALL)

add_executable(wave-host-qa host.cpp)
target_compile_features(wave-host-qa PRIVATE cxx_std_17)
target_compile_definitions(wave-host-qa PRIVATE
    JUCE_PLUGINHOST_AU=1 JUCE_PLUGINHOST_VST3=1 JUCE_USE_CURL=0
    JUCE_WEB_BROWSER=0 JUCE_USE_FLAC=0 JUCE_USE_OGGVORBIS=0)
target_link_libraries(wave-host-qa PRIVATE
    juce::juce_audio_processors_headless juce::juce_audio_formats)
