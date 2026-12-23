cmake_minimum_required(VERSION 3.22)
project(MUDPortable LANGUAGES C CXX)

set(MUD_GENERATED "${CMAKE_CURRENT_LIST_DIR}/../../generated" CACHE PATH "Directory produced by mud portable")
set(MUD_JUCE "" CACHE PATH "Local JUCE source checkout")
option(MUD_PORTABLE_TESTS "Build the processor/editor smoke test" OFF)

foreach(file metadata.json plugin.hpp libmud_kernel.a)
    if(NOT EXISTS "${MUD_GENERATED}/${file}")
        message(FATAL_ERROR "Missing ${file}. Pass -DMUD_GENERATED=/path/to/portable/generated")
    endif()
endforeach()
set_property(DIRECTORY APPEND PROPERTY CMAKE_CONFIGURE_DEPENDS "${MUD_GENERATED}/metadata.json")
file(READ "${MUD_GENERATED}/metadata.json" metadata)
foreach(key name code vendor editor_kind kind plugin_version)
    string(JSON ${key} GET "${metadata}" ${key})
endforeach()
if(NOT editor_kind STREQUAL "native")
    message(FATAL_ERROR "Portable builds require a native MUDX editor or the default inspector")
endif()
if(NOT name MATCHES "^[a-zA-Z_][a-zA-Z_0-9]*$" OR
   NOT code MATCHES "^[A-Z][a-zA-Z0-9][a-zA-Z0-9][a-zA-Z0-9]$")
    message(FATAL_ERROR "Invalid plugin name or four-character plugin code")
endif()
string(JSON shader GET "${metadata}" shader)
string(JSON midi_output GET "${metadata}" midi_output)
string(JSON midi ERROR_VARIABLE missing GET "${metadata}" midi)
if(missing)
    set(midi OFF)
endif()

if(MUD_JUCE)
    add_subdirectory("${MUD_JUCE}" juce EXCLUDE_FROM_ALL)
else()
    find_package(JUCE CONFIG REQUIRED)
endif()

# JUCE's manifest helper loads the VST3 after linking. Only native builds can
# execute that step. Cross builds export a directly scannable VST3 bundle.
set(auto_manifest TRUE)
if(CMAKE_CROSSCOMPILING)
    set(auto_manifest FALSE)
endif()
if(DEFINED MUD_TARGET)
    set(actual_target "")
    if(CMAKE_SYSTEM_NAME STREQUAL "Windows" AND JUCE_TARGET_ARCHITECTURE STREQUAL "x86_64")
        set(actual_target "windows-x64")
    elseif(CMAKE_SYSTEM_NAME STREQUAL "Linux")
        if(JUCE_TARGET_ARCHITECTURE STREQUAL "x86_64")
            set(actual_target "linux-x64")
        elseif(JUCE_TARGET_ARCHITECTURE STREQUAL "aarch64")
            set(actual_target "linux-arm64")
        endif()
    endif()
    if(NOT CMAKE_CROSSCOMPILING OR NOT actual_target STREQUAL MUD_TARGET)
        message(FATAL_ERROR "Expected a ${MUD_TARGET} toolchain, got ${CMAKE_SYSTEM_NAME} ${JUCE_TARGET_ARCHITECTURE}")
    endif()
endif()

set_property(DIRECTORY PROPERTY JUCE_COMPANY_NAME "${vendor}")
set(MUD_KIND "${kind}")
include(../PluginKind.cmake)
juce_add_plugin(MUDProduct
    VERSION "${plugin_version}"
    BUNDLE_ID "audio.mud.fx.${code}"
    PLUGIN_MANUFACTURER_CODE MudA
    PLUGIN_CODE "${code}"
    PRODUCT_NAME "${name}"
    FORMATS VST3 Standalone ${MUD_EXTRA_FORMATS}
    VST3_AUTO_MANIFEST ${auto_manifest}
    ${MUD_FORMAT}
    NEEDS_MIDI_INPUT ${midi}
    NEEDS_MIDI_OUTPUT ${midi_output}
    NEEDS_WEB_BROWSER FALSE
    NEEDS_CURL FALSE
    EDITOR_WANTS_KEYBOARD_FOCUS FALSE
    COPY_PLUGIN_AFTER_BUILD FALSE)
mud_add_clap("${code}")

target_sources(MUDProduct PRIVATE ../MUDHost.cpp)
target_compile_features(MUDProduct PUBLIC cxx_std_17)
target_include_directories(MUDProduct PRIVATE "${MUD_GENERATED}")
target_compile_definitions(MUDProduct PUBLIC
    JUCE_WEB_BROWSER=0 JUCE_USE_CURL=0 JUCE_VST3_CAN_REPLACE_VST2=0
    JUCE_USE_FLAC=0 JUCE_USE_OGGVORBIS=0)
target_link_libraries(MUDProduct
    PRIVATE juce::juce_audio_utils juce::juce_gui_extra "${MUD_GENERATED}/libmud_kernel.a"
    PUBLIC juce::juce_recommended_config_flags)
if(MSVC)
    target_compile_options(MUDProduct PRIVATE /utf-8 /bigobj)
else()
    set_source_files_properties(../MUDHost.cpp PROPERTIES COMPILE_OPTIONS
        "-fno-math-errno;-fno-trapping-math;-ffp-contract=on")
endif()
if(APPLE)
    target_link_libraries(MUDProduct PRIVATE "-framework Accelerate")
    if(shader)
        message(FATAL_ERROR "Use mud build on macOS for Metal shaders")
    endif()
elseif(shader)
    find_package(Vulkan REQUIRED)
    target_link_libraries(MUDProduct PRIVATE Vulkan::Vulkan)
    target_compile_definitions(MUDProduct PRIVATE MUD_SHADER=1 MUD_VULKAN=1)
endif()

if(MUD_PORTABLE_TESTS)
    enable_testing()
    add_executable(MUDSmoke ../../verification/portable/Smoke.cpp)
    target_include_directories(MUDSmoke PRIVATE "${MUD_GENERATED}")
    target_compile_features(MUDSmoke PRIVATE cxx_std_17)
    target_compile_definitions(MUDSmoke PRIVATE JUCE_PLUGINHOST_VST3=1 JUCE_MODAL_LOOPS_PERMITTED=1
        JUCE_WEB_BROWSER=0 JUCE_USE_CURL=0 JUCE_VST3_CAN_REPLACE_VST2=0)
    target_link_libraries(MUDSmoke PRIVATE juce::juce_audio_processors)
    if(MSVC)
        target_compile_options(MUDSmoke PRIVATE /utf-8 /bigobj)
    endif()
    if(shader)
        target_compile_definitions(MUDSmoke PRIVATE MUD_VULKAN=1)
        target_link_libraries(MUDSmoke PRIVATE Vulkan::Vulkan)
    endif()
    set_target_properties(MUDSmoke PROPERTIES RUNTIME_OUTPUT_DIRECTORY_RELEASE "${CMAKE_BINARY_DIR}/validation")
    # Validation must never rebuild the product it is checking.
    add_test(NAME processor_editor COMMAND MUDSmoke
        "$<TARGET_GENEX_EVAL:MUDProduct_VST3,$<TARGET_PROPERTY:MUDProduct_VST3,JUCE_PLUGIN_ARTEFACT_FILE>>"
        "${name}")
    if(CMAKE_SYSTEM_NAME STREQUAL "Linux")
        add_executable(MUDAnalysis ../../verification/analysis/check.cpp ../CallbackProbe.cpp)
        target_include_directories(MUDAnalysis PRIVATE ..)
        target_compile_features(MUDAnalysis PRIVATE cxx_std_17)
        target_compile_definitions(MUDAnalysis PRIVATE JUCE_USE_CURL=0)
        target_link_libraries(MUDAnalysis PRIVATE juce::juce_core)
        add_test(NAME analysis COMMAND MUDAnalysis)
    endif()
endif()

include(../Automation.cmake)
