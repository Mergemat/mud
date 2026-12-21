cmake_minimum_required(VERSION 3.22)
project(MUDHostQA LANGUAGES C CXX OBJCXX)

# The host needs neither juceaide nor any plug-in or editor sources.
set(JUCE_MODULES_ONLY ON CACHE BOOL "" FORCE)
add_subdirectory("${JUCE_DIR}" juce EXCLUDE_FROM_ALL)

add_executable(mud-host-qa host.cpp)
target_compile_features(mud-host-qa PRIVATE cxx_std_17)
target_compile_definitions(mud-host-qa PRIVATE
    JUCE_PLUGINHOST_AU=1 JUCE_PLUGINHOST_VST3=1 JUCE_USE_CURL=0
    JUCE_WEB_BROWSER=0 JUCE_USE_FLAC=0 JUCE_USE_OGGVORBIS=0)
target_link_libraries(mud-host-qa PRIVATE
    juce::juce_audio_processors_headless juce::juce_audio_formats)

add_executable(mud-surround-qa EXCLUDE_FROM_ALL surround.cpp)
target_compile_features(mud-surround-qa PRIVATE cxx_std_17)
target_compile_definitions(mud-surround-qa PRIVATE JUCE_PLUGINHOST_VST3=1 JUCE_USE_CURL=0
    JUCE_WEB_BROWSER=0 JUCE_USE_FLAC=0 JUCE_USE_OGGVORBIS=0)
target_link_libraries(mud-surround-qa PRIVATE juce::juce_audio_processors_headless)

add_executable(mud-au-automation EXCLUDE_FROM_ALL au.cpp)
target_compile_features(mud-au-automation PRIVATE cxx_std_17)
target_link_libraries(mud-au-automation PRIVATE "-framework CoreFoundation" "-framework AudioToolbox")

add_executable(mud-vst3-automation EXCLUDE_FROM_ALL automation.cpp)
target_compile_features(mud-vst3-automation PRIVATE cxx_std_17)
target_include_directories(mud-vst3-automation PRIVATE
    "${JUCE_DIR}/modules/juce_audio_processors_headless/format_types/VST3_SDK")
target_link_libraries(mud-vst3-automation PRIVATE "-framework CoreFoundation")

if(MUD_MEDIA_DIR)
    add_executable(mud-media-qa EXCLUDE_FROM_ALL media.cpp)
    target_compile_features(mud-media-qa PRIVATE cxx_std_17)
    target_include_directories(mud-media-qa PRIVATE "../../host" "${MUD_MEDIA_DIR}")
    target_compile_definitions(mud-media-qa PRIVATE
        JucePlugin_Name="Media" JucePlugin_PluginCode=0x4d647864
        JucePlugin_WantsMidiInput=0 JucePlugin_ProducesMidiOutput=0
        JUCE_WEB_BROWSER=0 JUCE_USE_CURL=0 JUCE_USE_FLAC=0 JUCE_USE_OGGVORBIS=0)
    target_link_libraries(mud-media-qa PRIVATE juce::juce_audio_utils juce::juce_gui_extra "-framework Accelerate")
endif()
