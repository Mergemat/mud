cmake_minimum_required(VERSION 3.22)
project(MUDProduct LANGUAGES C CXX)

set(MUD_GENERATED "${CMAKE_CURRENT_BINARY_DIR}/generated" CACHE PATH "Output from mud build --portable")
set(MUD_JUCE "" CACHE PATH "JUCE source tree")
set(manifest "${MUD_GENERATED}/metadata.json")
set_property(DIRECTORY APPEND PROPERTY CMAKE_CONFIGURE_DEPENDS "${manifest}")
file(READ "${manifest}" metadata)
foreach(key name code vendor kind plugin_version midi midi_output editor_kind shader kernel)
    string(TOUPPER "${key}" field)
    string(JSON MUD_${field} GET "${metadata}" ${key})
endforeach()
if(NOT MUD_NAME MATCHES "^[a-zA-Z_][a-zA-Z0-9_]*$" OR
   NOT MUD_CODE MATCHES "^[A-Z][a-zA-Z0-9][a-zA-Z0-9][a-zA-Z0-9]$")
    message(FATAL_ERROR "Expected a plugin identifier and four-character code")
endif()

set(formats VST3 Standalone)
if(APPLE)
    enable_language(OBJC OBJCXX)
    list(APPEND formats AU)
elseif(NOT WIN32 AND NOT CMAKE_SYSTEM_NAME STREQUAL "Linux")
    message(FATAL_ERROR "Unsupported MUD platform: ${CMAKE_SYSTEM_NAME}")
endif()
if(MUD_JUCE)
    add_subdirectory("${MUD_JUCE}" juce EXCLUDE_FROM_ALL)
else()
    find_package(JUCE CONFIG REQUIRED)
endif()

set_property(DIRECTORY PROPERTY JUCE_COMPANY_NAME "${MUD_VENDOR}")
include(PluginKind.cmake)
juce_add_plugin(MUDProduct
    VERSION "${MUD_PLUGIN_VERSION}"
    BUNDLE_ID "audio.mud.fx.${MUD_CODE}"
    PLUGIN_MANUFACTURER_CODE MudA
    PLUGIN_CODE "${MUD_CODE}"
    PRODUCT_NAME "${MUD_NAME}"
    AU_EXPORT_PREFIX "MudA${MUD_CODE}AU"
    AU_SANDBOX_SAFE TRUE
    FORMATS ${formats} ${MUD_EXTRA_FORMATS}
    VST3_AUTO_MANIFEST FALSE
    ${MUD_FORMAT}
    NEEDS_MIDI_INPUT ${MUD_MIDI}
    NEEDS_MIDI_OUTPUT ${MUD_MIDI_OUTPUT}
    NEEDS_CURL FALSE
    EDITOR_WANTS_KEYBOARD_FOCUS FALSE
    MICROPHONE_PERMISSION_ENABLED TRUE
    MICROPHONE_PERMISSION_TEXT "Enable live input to process audio with ${MUD_NAME}."
    COPY_PLUGIN_AFTER_BUILD FALSE)
mud_add_clap("${MUD_CODE}")
if(MUD_KIND STREQUAL "instrument" OR MUD_KIND STREQUAL "generator")
    target_compile_definitions(MUDProduct PRIVATE MUD_OUTPUT_ONLY=1)
endif()
target_sources(MUDProduct PRIVATE MUDHost.cpp)
target_compile_definitions(MUDProduct PRIVATE MUD_NATIVE_VIEW=1)
juce_add_binary_data(MUDScene NAMESPACE MUDScene HEADER_NAME MUDScene.h
    SOURCES "${MUD_GENERATED}/editor.json")
set_target_properties(MUDScene PROPERTIES POSITION_INDEPENDENT_CODE ON)
juce_add_binary_data(MUDPresets NAMESPACE MUDPresets HEADER_NAME MUDPresets.h
    SOURCES "${MUD_GENERATED}/presets.json")
set_target_properties(MUDPresets PROPERTIES POSITION_INDEPENDENT_CODE ON)
target_link_libraries(MUDProduct PRIVATE MUDScene MUDPresets)
if(MUD_SHADER AND NOT APPLE)
    find_package(Vulkan 1.1 REQUIRED)
    target_compile_definitions(MUDProduct PRIVATE MUD_SHADER=1 MUD_VULKAN=1)
    target_link_libraries(MUDProduct PRIVATE Vulkan::Vulkan)
endif()
target_include_directories(MUDProduct PRIVATE
    "${CMAKE_CURRENT_BINARY_DIR}" "${MUD_GENERATED}" "${CMAKE_CURRENT_SOURCE_DIR}")
target_compile_features(MUDProduct PUBLIC cxx_std_17)
target_compile_definitions(MUDProduct PUBLIC
    JUCE_WEB_BROWSER=0 JUCE_USE_CURL=0 JUCE_VST3_CAN_REPLACE_VST2=0
    JUCE_USE_FLAC=0 JUCE_USE_OGGVORBIS=0)
target_link_libraries(MUDProduct
    PRIVATE juce::juce_audio_utils
    PUBLIC juce::juce_recommended_config_flags)
set(kernel "${MUD_GENERATED}/${MUD_KERNEL}")
if(NOT EXISTS "${kernel}")
    message(FATAL_ERROR "Missing native DSP library: ${kernel}")
endif()
if(NOT WIN32)
    if(NOT MUD_KERNEL STREQUAL "libmud_kernel.a")
        message(FATAL_ERROR "Export the DSP for ${CMAKE_SYSTEM_NAME} with mud build --portable")
    endif()
    target_link_libraries(MUDProduct PRIVATE "${kernel}")
    set_source_files_properties(MUDHost.cpp PROPERTIES COMPILE_OPTIONS
        "-fno-math-errno;-fno-trapping-math;-ffp-contract=on")
endif()
include(Automation.cmake)

# The manifest helper loads the finished plugin, including its local dependencies.
if(NOT CMAKE_CROSSCOMPILING)
    juce_enable_vst3_manifest_step(MUDProduct)
endif()
include("platform/${CMAKE_SYSTEM_NAME}.cmake")
foreach(format IN LISTS formats)
    set(target MUDProduct_${format})
    if(format STREQUAL "Standalone" AND NOT APPLE)
        install(TARGETS ${target} RUNTIME DESTINATION .)
    else()
        set(bundle "$<TARGET_GENEX_EVAL:${target},$<TARGET_PROPERTY:${target},JUCE_PLUGIN_ARTEFACT_FILE>>")
        install(DIRECTORY "${bundle}" DESTINATION . USE_SOURCE_PERMISSIONS)
    endif()
endforeach()

if(MUD_SHADER_TEST AND MUD_SHADER)
    add_executable(MUDShaderTest EXCLUDE_FROM_ALL "${MUD_SHADER_TEST}")
    target_include_directories(MUDShaderTest PRIVATE $<TARGET_PROPERTY:MUDProduct,INCLUDE_DIRECTORIES>)
    target_compile_definitions(MUDShaderTest PRIVATE MUD_SHADER=1 JUCE_GLOBAL_MODULE_SETTINGS_INCLUDED=1)
    target_link_libraries(MUDShaderTest PRIVATE MUDProduct)
    if(APPLE)
        set_source_files_properties("${MUD_SHADER_TEST}" PROPERTIES LANGUAGE OBJCXX)
        target_link_libraries(MUDShaderTest PRIVATE "-framework Metal" "-framework IOSurface" "-framework Accelerate")
    else()
        target_link_libraries(MUDShaderTest PRIVATE Vulkan::Vulkan)
    endif()
endif()

if(MUD_SAMPLE_TEST)
    add_executable(MUDSampleTest EXCLUDE_FROM_ALL "${MUD_SAMPLE_TEST}")
    target_include_directories(MUDSampleTest PRIVATE $<TARGET_PROPERTY:MUDProduct,INCLUDE_DIRECTORIES>)
    target_compile_definitions(MUDSampleTest PRIVATE JUCE_GLOBAL_MODULE_SETTINGS_INCLUDED=1)
    target_link_libraries(MUDSampleTest PRIVATE MUDProduct)
endif()

if(MUD_PRESET_TEST)
    add_executable(MUDPresetTest EXCLUDE_FROM_ALL "${MUD_PRESET_TEST}")
    target_include_directories(MUDPresetTest PRIVATE $<TARGET_PROPERTY:MUDProduct,INCLUDE_DIRECTORIES>)
    target_compile_definitions(MUDPresetTest PRIVATE JUCE_GLOBAL_MODULE_SETTINGS_INCLUDED=1)
    target_link_libraries(MUDPresetTest PRIVATE MUDProduct)
endif()
