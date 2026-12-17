cmake_minimum_required(VERSION 3.22)
project(MUDEditorMeasurement LANGUAGES C CXX OBJC OBJCXX)
set(JUCE_MODULES_ONLY ON CACHE BOOL "" FORCE)
add_subdirectory("${JUCE_DIR}" juce EXCLUDE_FROM_ALL)

# Reuse MUD's product loader and isolation checks, never its DSP or editor.
set(HOST "${CMAKE_CURRENT_SOURCE_DIR}/../../../host")
add_executable(mud-editor-cpu Timing.mm "${HOST}/validate/Probe.cpp" "${HOST}/CallbackProbe.cpp")
target_include_directories(mud-editor-cpu PRIVATE "${HOST}/validate")
target_compile_features(mud-editor-cpu PRIVATE cxx_std_17)
target_compile_definitions(mud-editor-cpu PRIVATE
    MUD_PROBE_EDITOR=1 JUCE_PLUGINHOST_AU=1 JUCE_PLUGINHOST_VST3=1 JUCE_USE_CURL=0
    JUCE_WEB_BROWSER=0 JUCE_USE_FLAC=0 JUCE_USE_OGGVORBIS=0)
target_link_libraries(mud-editor-cpu PRIVATE juce::juce_audio_processors juce::juce_audio_formats
    "-framework WebKit" "-framework CoreAudioKit")

# A separately loaded image provides a positive control for the allocation
# counter. Export only its entry point, as in a packaged MUD plugin.
add_library(allocation-control MODULE Control.cpp)
target_compile_features(allocation-control PRIVATE cxx_std_17)
target_link_options(allocation-control PRIVATE "LINKER:-exported_symbol,_exerciseAllocations")
