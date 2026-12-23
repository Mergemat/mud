cmake_minimum_required(VERSION 3.22)
if(NOT DEFINED MUD_PLUGIN_VERSION)
    set(MUD_PLUGIN_VERSION "0.1.0")
endif()
project(MUDProduct VERSION ${MUD_PLUGIN_VERSION} LANGUAGES C CXX OBJC OBJCXX)
if(NOT CMAKE_SYSTEM_NAME STREQUAL "Darwin")
    message(FATAL_ERROR "The MUD host currently targets macOS")
endif()
if(NOT MUD_NAME MATCHES "^[a-zA-Z_][a-zA-Z0-9_]*$" OR
   NOT MUD_CODE MATCHES "^[A-Z][a-zA-Z0-9][a-zA-Z0-9][a-zA-Z0-9]$")
    message(FATAL_ERROR "Expected a plugin identifier and four-character code")
endif()

if(MUD_SHARED)
    find_package(JUCE CONFIG REQUIRED NO_DEFAULT_PATH)
else()
    add_subdirectory("${MUD_JUCE}" juce EXCLUDE_FROM_ALL)
endif()
# Vendor controls the display name independently of plugin identity.
if(NOT DEFINED MUD_VENDOR)
    set(MUD_VENDOR "MUD")
endif()
# Inherit the name so even JUCE option names (e.g. FORMATS) work as brands.
set_property(DIRECTORY PROPERTY JUCE_COMPANY_NAME "${MUD_VENDOR}")
set(MUD_BROWSER 1)
if(MUD_NATIVE_VIEW)
    set(MUD_BROWSER 0)
endif()
if(NOT DEFINED MUD_MIDI_OUT)
    set(MUD_MIDI_OUT FALSE)
endif()
include(PluginKind.cmake)
juce_add_plugin(MUDProduct
    BUNDLE_ID "audio.mud.fx.${MUD_CODE}"
    PLUGIN_MANUFACTURER_CODE MudA
    PLUGIN_CODE "${MUD_CODE}"
    PRODUCT_NAME "${MUD_NAME}"
    AU_EXPORT_PREFIX "MudA${MUD_CODE}AU"
    AU_SANDBOX_SAFE TRUE
    FORMATS AU VST3 Standalone ${MUD_EXTRA_FORMATS}
    ${MUD_FORMAT}
    NEEDS_MIDI_INPUT ${MUD_MIDI}
    NEEDS_MIDI_OUTPUT ${MUD_MIDI_OUT}
    NEEDS_WEB_BROWSER ${MUD_BROWSER}
    NEEDS_CURL FALSE
    EDITOR_WANTS_KEYBOARD_FOCUS FALSE
    MICROPHONE_PERMISSION_ENABLED TRUE
    MICROPHONE_PERMISSION_TEXT "Enable live input to process audio with ${MUD_NAME}."
    COPY_PLUGIN_AFTER_BUILD FALSE)
mud_add_clap("${MUD_CODE}")
target_sources(MUDProduct PRIVATE MUDHost.cpp)
# Match the offline Clang kernel's floating-point contract. Keep NaN checks.
set_source_files_properties(MUDHost.cpp PROPERTIES COMPILE_OPTIONS
    "-fno-math-errno;-fno-trapping-math;-ffp-contract=on")
target_include_directories(MUDProduct PRIVATE "${CMAKE_CURRENT_BINARY_DIR}/generated")
target_compile_features(MUDProduct PUBLIC cxx_std_17)
target_compile_definitions(MUDProduct PUBLIC
    JUCE_WEB_BROWSER=${MUD_BROWSER} JUCE_USE_CURL=0
    JUCE_VST3_CAN_REPLACE_VST2=0 JUCE_USE_FLAC=0 JUCE_USE_OGGVORBIS=0)
target_link_libraries(MUDProduct
    PRIVATE juce::juce_audio_utils juce::juce_gui_extra
    PUBLIC juce::juce_recommended_config_flags)
if(DEFINED MUD_KERNEL_LIB AND EXISTS "${MUD_KERNEL_LIB}")
    target_link_libraries(MUDProduct PRIVATE "${MUD_KERNEL_LIB}")
endif()

if(MUD_NATIVE_VIEW)
    target_compile_definitions(MUDProduct PRIVATE MUD_NATIVE_VIEW=1)
    target_link_libraries(MUDProduct PRIVATE "-framework Accelerate")
    if(MUD_SHADER)
        set_source_files_properties(MUDHost.cpp PROPERTIES LANGUAGE OBJCXX)
        set_property(SOURCE MUDHost.cpp APPEND PROPERTY COMPILE_OPTIONS "-fno-objc-arc")
        target_compile_definitions(MUDProduct PRIVATE MUD_SHADER=1)
        target_link_libraries(MUDProduct PRIVATE "-framework Metal")
    endif()
endif()

# Only the shared-code target can reuse JUCE implementation objects. All
# format wrappers, their definitions and their linked images stay local.
if(MUD_CLI AND MUD_SHARED AND CMAKE_GENERATOR STREQUAL "Ninja")
    foreach(lang C CXX OBJC OBJCXX)
        if(CMAKE_${lang}_COMPILER_ID STREQUAL "AppleClang")
            set_property(TARGET MUDProduct PROPERTY ${lang}_COMPILER_LAUNCHER
                "${MUD_CLI};__compile;${MUD_SHARED};${JUCE_MODULES_DIR}")
        endif()
    endforeach()
endif()

# Preserve exported format entry points and drop unused static module code.
foreach(wrapper AU VST3 Standalone)
    target_link_options(MUDProduct_${wrapper} PRIVATE "LINKER:-dead_strip,-dead_strip_dylibs,-x")
endforeach()

# A host can carry another copy of JUCE. Exporting C++ weak symbols lets
# the loader merge code that refers to different per-image static data,
# which can crash an editor as soon as it receives a WebKit message.
target_link_options(MUDProduct_VST3 PRIVATE
    "LINKER:-exported_symbol,_GetPluginFactory"
    "LINKER:-exported_symbol,_bundleEntry"
    "LINKER:-exported_symbol,_bundleExit")
target_link_options(MUDProduct_AU PRIVATE "LINKER:-exported_symbol,_MudA${MUD_CODE}AUFactory")

# Explicit opt-in. This reuses the exact product's compiled module and editor.
add_executable(MUDBridgeQA EXCLUDE_FROM_ALL BridgeQA.mm CallbackProbe.cpp)
target_include_directories(MUDBridgeQA PRIVATE $<TARGET_PROPERTY:MUDProduct,INCLUDE_DIRECTORIES>)
target_link_libraries(MUDBridgeQA PRIVATE MUDProduct "-framework WebKit")
target_compile_definitions(MUDBridgeQA PRIVATE JucePlugin_Build_Standalone=1)

include(Automation.cmake)

if(TARGET MUDProduct_AAX)
    foreach(entry CanUnloadNow GetClassFactory GetSDKVersion RegisterComponent RegisterPlugin Shutdown Startup)
        target_link_options(MUDProduct_AAX PRIVATE "LINKER:-exported_symbol,_ACF${entry}")
    endforeach()
endif()
