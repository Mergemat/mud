cmake_minimum_required(VERSION 3.22)
project(WaveProduct VERSION 0.1.0 LANGUAGES C CXX OBJC OBJCXX)
if(NOT CMAKE_SYSTEM_NAME STREQUAL "Darwin")
    message(FATAL_ERROR "The Wave host currently targets macOS")
endif()
if(NOT WAVE_NAME MATCHES "^[a-zA-Z_][a-zA-Z0-9_]*$" OR
   NOT WAVE_CODE MATCHES "^[A-Z][a-zA-Z0-9][a-zA-Z0-9][a-zA-Z0-9]$")
    message(FATAL_ERROR "Expected a plugin identifier and four-character code")
endif()

add_subdirectory("${WAVE_JUCE}" juce EXCLUDE_FROM_ALL)
juce_add_plugin(WaveProduct
    COMPANY_NAME "Wave"
    BUNDLE_ID "dev.wavelang.fx.${WAVE_CODE}"
    PLUGIN_MANUFACTURER_CODE Wave
    PLUGIN_CODE "${WAVE_CODE}"
    PRODUCT_NAME "${WAVE_NAME}"
    AU_EXPORT_PREFIX "Wave${WAVE_CODE}AU"
    AU_SANDBOX_SAFE TRUE
    FORMATS AU VST3 Standalone
    VST3_CATEGORIES Fx
    NEEDS_WEB_BROWSER TRUE
    NEEDS_CURL FALSE
    EDITOR_WANTS_KEYBOARD_FOCUS TRUE
    MICROPHONE_PERMISSION_ENABLED TRUE
    MICROPHONE_PERMISSION_TEXT "Enable live input to process audio with ${WAVE_NAME}."
    COPY_PLUGIN_AFTER_BUILD FALSE)
target_sources(WaveProduct PRIVATE WaveHost.cpp)
# Match the offline Clang kernel's floating-point contract. Keep NaN checks.
set_source_files_properties(WaveHost.cpp PROPERTIES COMPILE_OPTIONS
    "-fno-math-errno;-fno-trapping-math;-ffp-contract=on")
target_include_directories(WaveProduct PRIVATE "${CMAKE_CURRENT_BINARY_DIR}/generated")
target_compile_features(WaveProduct PUBLIC cxx_std_17)
target_compile_definitions(WaveProduct PUBLIC
    JUCE_WEB_BROWSER=1 JUCE_USE_CURL=0
    JUCE_VST3_CAN_REPLACE_VST2=0 JUCE_USE_FLAC=0 JUCE_USE_OGGVORBIS=0)
target_link_libraries(WaveProduct
    PRIVATE juce::juce_audio_utils juce::juce_gui_extra
    PUBLIC juce::juce_recommended_config_flags)

# Preserve exported format entry points and drop unused static module code.
foreach(wrapper AU VST3 Standalone)
    target_link_options(WaveProduct_${wrapper} PRIVATE "LINKER:-dead_strip,-x")
endforeach()

# Explicit opt-in. This reuses the exact product's compiled module and editor.
add_executable(WaveBridgeQA EXCLUDE_FROM_ALL BridgeQA.mm CallbackProbe.cpp)
target_include_directories(WaveBridgeQA PRIVATE $<TARGET_PROPERTY:WaveProduct,INCLUDE_DIRECTORIES>)
target_link_libraries(WaveBridgeQA PRIVATE WaveProduct "-framework WebKit")
target_compile_definitions(WaveBridgeQA PRIVATE JucePlugin_Build_Standalone=1)
