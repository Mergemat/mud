# JUCE-free MUD CLAP-first host using MIT `clap` + `clap-wrapper`.
# Builds CLAP (.clap), VST3 (.vst3), AUv2 (.component on macOS), and Standalone.

cmake_minimum_required(VERSION 3.22)
cmake_policy(SET CMP0091 NEW)
set(CMAKE_MSVC_RUNTIME_LIBRARY "MultiThreaded$<$<CONFIG:Debug>:Debug>DLL" CACHE STRING "" FORCE)
set(SMTG_USE_STATIC_CRT OFF CACHE BOOL "" FORCE)
project(MUDClapProduct LANGUAGES C CXX)

set(CMAKE_C_STANDARD 11)
set(CMAKE_CXX_STANDARD 17)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_POSITION_INDEPENDENT_CODE ON)
if(APPLE AND NOT DEFINED CMAKE_OSX_DEPLOYMENT_TARGET)
    set(CMAKE_OSX_DEPLOYMENT_TARGET 11.0 CACHE STRING "Minimum macOS version")
endif()

if(APPLE)
    enable_language(OBJC OBJCXX)
endif()

set(MUD_GENERATED "${CMAKE_CURRENT_BINARY_DIR}/generated" CACHE PATH "Output from mud build --portable")
set(MUD_SDK_DIR "" CACHE PATH "MUD desktop SDK directory containing clap, clap-wrapper, vst3sdk, AudioUnitSDK")
set(CLAP_WRAPPER_DOWNLOAD_DEPENDENCIES OFF CACHE BOOL "Download missing SDKs via CPM")

set(manifest "${MUD_GENERATED}/metadata.json")
set_property(DIRECTORY APPEND PROPERTY CMAKE_CONFIGURE_DEPENDS "${manifest}")
if(EXISTS "${MUD_GENERATED}/presets.json")
    set_property(DIRECTORY APPEND PROPERTY CMAKE_CONFIGURE_DEPENDS "${MUD_GENERATED}/presets.json")
endif()
if(EXISTS "${MUD_GENERATED}/editor.json")
    set_property(DIRECTORY APPEND PROPERTY CMAKE_CONFIGURE_DEPENDS "${MUD_GENERATED}/editor.json")
endif()

file(READ "${manifest}" metadata)
foreach(key name code vendor kind plugin_version midi midi_output kernel)
    string(TOUPPER "${key}" field)
    string(JSON MUD_${field} GET "${metadata}" ${key})
endforeach()

if(NOT MUD_NAME MATCHES "^[a-zA-Z_][a-zA-Z0-9_]*$" OR
   NOT MUD_CODE MATCHES "^[A-Z][a-zA-Z0-9][a-zA-Z0-9][a-zA-Z0-9]$")
    message(FATAL_ERROR "Expected a plugin identifier and four-character code")
endif()

# Wire SDK paths from MUD_SDK_DIR when provided.
if(MUD_SDK_DIR)
    if(NOT CLAP_SDK_ROOT AND EXISTS "${MUD_SDK_DIR}/clap/include/clap/clap.h")
        set(CLAP_SDK_ROOT "${MUD_SDK_DIR}/clap" CACHE PATH "" FORCE)
    endif()
    if(NOT CLAP_WRAPPER_DIR AND EXISTS "${MUD_SDK_DIR}/clap-wrapper/CMakeLists.txt")
        set(CLAP_WRAPPER_DIR "${MUD_SDK_DIR}/clap-wrapper" CACHE PATH "" FORCE)
    endif()
    if(NOT VST3_SDK_ROOT AND EXISTS "${MUD_SDK_DIR}/vst3sdk/pluginterfaces/vst/ivstaudioprocessor.h")
        set(VST3_SDK_ROOT "${MUD_SDK_DIR}/vst3sdk" CACHE PATH "" FORCE)
    endif()
    if(APPLE AND NOT AUDIOUNIT_SDK_ROOT AND EXISTS "${MUD_SDK_DIR}/AudioUnitSDK/src/AudioUnitSDK")
        set(AUDIOUNIT_SDK_ROOT "${MUD_SDK_DIR}/AudioUnitSDK" CACHE PATH "" FORCE)
    endif()
    if(WIN32 AND NOT WIL_SDK_ROOT AND EXISTS "${MUD_SDK_DIR}/wil/include/wil/common.h")
        set(WIL_SDK_ROOT "${MUD_SDK_DIR}/wil" CACHE PATH "" FORCE)
    endif()
    if(UNIX AND NOT APPLE)
        if(NOT RTAUDIO_SDK_ROOT AND EXISTS "${MUD_SDK_DIR}/rtaudio/RtAudio.h")
            set(RTAUDIO_SDK_ROOT "${MUD_SDK_DIR}/rtaudio" CACHE PATH "" FORCE)
        endif()
        if(NOT RTMIDI_SDK_ROOT AND EXISTS "${MUD_SDK_DIR}/rtmidi/RtMidi.h")
            set(RTMIDI_SDK_ROOT "${MUD_SDK_DIR}/rtmidi" CACHE PATH "" FORCE)
        endif()
    endif()
endif()

if(NOT CLAP_SDK_ROOT OR NOT EXISTS "${CLAP_SDK_ROOT}/include/clap/clap.h")
    message(FATAL_ERROR "CLAP SDK not found. Set CLAP_SDK_ROOT or MUD_SDK_DIR.")
endif()
if(NOT CLAP_WRAPPER_DIR OR NOT EXISTS "${CLAP_WRAPPER_DIR}/CMakeLists.txt")
    message(FATAL_ERROR "clap-wrapper not found. Set CLAP_WRAPPER_DIR or MUD_SDK_DIR.")
endif()

add_subdirectory("${CLAP_SDK_ROOT}" clap EXCLUDE_FROM_ALL)
add_subdirectory("${CLAP_WRAPPER_DIR}" clap-wrapper EXCLUDE_FROM_ALL)

include("${CMAKE_CURRENT_SOURCE_DIR}/embed_data.cmake")
set(embedded_c "${CMAKE_CURRENT_BINARY_DIR}/mud_embedded_data.c")
mud_generate_embedded_data(
    "${MUD_GENERATED}/presets.json"
    "${MUD_GENERATED}/editor.json"
    "${embedded_c}"
)

set(kernel "${MUD_GENERATED}/${MUD_KERNEL}")
if(NOT EXISTS "${kernel}")
    message(FATAL_ERROR "Missing native Blood DSP/CLAP library: ${kernel}")
endif()

set(MUD_CLAP_ID "audio.mud.fx.${MUD_CODE}")
set(MUD_IS_INSTRUMENT 0)
set(MUD_AU_TYPE "aufx")
if(MUD_KIND STREQUAL "instrument")
    set(MUD_IS_INSTRUMENT 1)
    set(MUD_AU_TYPE "aumu")
elseif(MUD_KIND STREQUAL "generator")
    set(MUD_IS_INSTRUMENT 1)
    set(MUD_AU_TYPE "augn")
endif()

set(MUD_UI_DIR "${CMAKE_CURRENT_SOURCE_DIR}/../ui")
set(MUD_IMPL_SOURCES
    "${CMAKE_CURRENT_SOURCE_DIR}/mud_clap_shim.c"
    "${CMAKE_CURRENT_SOURCE_DIR}/mud_gui_bridge.c"
    "${embedded_c}"
)
if(APPLE)
    list(APPEND MUD_IMPL_SOURCES
        "${CMAKE_CURRENT_SOURCE_DIR}/mud_gui_os_macos.mm"
        "${MUD_UI_DIR}/macos_view.mm"
    )
elseif(WIN32)
    list(APPEND MUD_IMPL_SOURCES
        "${MUD_UI_DIR}/win32_view.c"
        "${MUD_UI_DIR}/vulkan_shader.c"
    )
else()
    list(APPEND MUD_IMPL_SOURCES
        "${MUD_UI_DIR}/x11_view.c"
        "${MUD_UI_DIR}/vulkan_shader.c"
    )
endif()

add_library(MUDProduct_impl STATIC ${MUD_IMPL_SOURCES})
set_target_properties(MUDProduct_impl PROPERTIES
    C_STANDARD 11
    CXX_STANDARD 17
    POSITION_INDEPENDENT_CODE ON
)
target_include_directories(MUDProduct_impl PUBLIC
    "${CMAKE_CURRENT_SOURCE_DIR}"
    "${MUD_UI_DIR}"
)
target_compile_definitions(MUDProduct_impl PRIVATE
    MUD_PLUGIN_ID="${MUD_CLAP_ID}"
    MUD_PLUGIN_NAME="${MUD_NAME}"
    MUD_PLUGIN_VENDOR="${MUD_VENDOR}"
    MUD_PLUGIN_VERSION="${MUD_PLUGIN_VERSION}"
    MUD_IS_INSTRUMENT=${MUD_IS_INSTRUMENT}
)
target_link_libraries(MUDProduct_impl PUBLIC clap clap-wrapper-extensions)

if(WIN32)
    target_compile_definitions(MUDProduct_impl PRIVATE
        MUD_KERNEL_DLL="${MUD_KERNEL}"
        MUD_PLATFORM_VIEW_NO_DIRECT_UI_LINK=1
    )
    target_link_libraries(MUDProduct_impl PUBLIC user32 gdi32 shell32)
else()
    target_link_libraries(MUDProduct_impl PUBLIC "${kernel}")
    if(APPLE)
        # Zero JUCE / WebKit / DiscRecording: only minimal Cocoa/Metal/CoreGraphics + Blood Security/CF.
        target_link_libraries(MUDProduct_impl PUBLIC
            "-framework AppKit"
            "-framework CoreGraphics"
            "-framework QuartzCore"
            "-framework Metal"
            "-framework Foundation"
            "-framework CoreFoundation"
            "-framework Security"
        )
    elseif(UNIX)
        find_package(X11 REQUIRED)
        target_include_directories(MUDProduct_impl PRIVATE ${X11_INCLUDE_DIR})
        target_link_libraries(MUDProduct_impl PUBLIC ${X11_LIBRARIES} dl pthread m)
    endif()
endif()

set(MUD_FORMATS CLAP)
if(VST3_SDK_ROOT AND EXISTS "${VST3_SDK_ROOT}/pluginterfaces/vst/ivstaudioprocessor.h")
    list(APPEND MUD_FORMATS VST3)
endif()
if(APPLE AND AUDIOUNIT_SDK_ROOT AND EXISTS "${AUDIOUNIT_SDK_ROOT}/src/AudioUnitSDK")
    list(APPEND MUD_FORMATS AUV2)
endif()

set(MUD_BUILD_STANDALONE ON)
if(WIN32 AND NOT (WIL_SDK_ROOT AND EXISTS "${WIL_SDK_ROOT}/include/wil/common.h"))
    set(MUD_BUILD_STANDALONE OFF)
elseif(UNIX AND NOT APPLE AND NOT (RTAUDIO_SDK_ROOT AND RTMIDI_SDK_ROOT))
    set(MUD_BUILD_STANDALONE OFF)
endif()

set(MUD_ASSETS_DIR "${CMAKE_CURRENT_BINARY_DIR}/products")

set(MUD_MACOS_NO_IBTOOL OFF)
if(APPLE AND MUD_BUILD_STANDALONE)
    execute_process(COMMAND /usr/bin/xcrun --find ibtool
        RESULT_VARIABLE _mud_ibtool_rc OUTPUT_QUIET ERROR_QUIET)
    if(NOT _mud_ibtool_rc EQUAL 0)
        set(MUD_MACOS_NO_IBTOOL ON)
    endif()
endif()

set(standalone_args "")
if(MUD_BUILD_STANDALONE AND NOT MUD_MACOS_NO_IBTOOL)
    set(standalone_args
        STANDALONE_CONFIGURATIONS
            standalone "${MUD_NAME}" "${MUD_CLAP_ID}"
        STANDALONE_WINDOW_SIZE "640x360"
        STANDALONE_BACKGROUND_COLOR "#0d1117"
    )
endif()

make_clapfirst_plugins(
    TARGET_NAME MUDProduct
    IMPL_TARGET MUDProduct_impl
    OUTPUT_NAME "${MUD_NAME}"
    ENTRY_SOURCE "${CMAKE_CURRENT_SOURCE_DIR}/mud_clap_entry.cpp"
    BUNDLE_IDENTIFIER "${MUD_CLAP_ID}"
    BUNDLE_VERSION "${MUD_PLUGIN_VERSION}"
    COPY_AFTER_BUILD FALSE
    WINDOWS_FOLDER_VST3 TRUE
    PLUGIN_FORMATS ${MUD_FORMATS}
    ASSET_OUTPUT_DIRECTORY "${MUD_ASSETS_DIR}"
    AUV2_MANUFACTURER_NAME "${MUD_VENDOR}"
    AUV2_MANUFACTURER_CODE "MudA"
    AUV2_SUBTYPE_CODE "${MUD_CODE}"
    AUV2_INSTRUMENT_TYPE "${MUD_AU_TYPE}"
    ${standalone_args}
)

if(UNIX AND NOT APPLE)
    # Keep embedded Blood runtime TLS/exit hooks safe across DAW/validator dlclose(),
    # matching Windows permanent DLL pinning and macOS ObjC image retention.
    if(TARGET MUDProduct_clap)
        target_link_options(MUDProduct_clap PRIVATE "-Wl,-z,nodelete")
    endif()
    if(TARGET MUDProduct_vst3)
        target_link_options(MUDProduct_vst3 PRIVATE "-Wl,-z,nodelete")
    endif()
endif()

# CommandLineTools-only macOS standalone using clap-wrapper's CoreAudio/CoreMIDI
# host and AppDelegate without requiring Xcode's `ibtool`.
if(APPLE AND MUD_BUILD_STANDALONE AND MUD_MACOS_NO_IBTOOL)
    set(_cw_sa "${CLAP_WRAPPER_DIR}/src/detail/standalone")
    add_library(MUDProduct_sa_lib STATIC
        "${_cw_sa}/entry.cpp"
        "${_cw_sa}/standalone_host.cpp"
        "${_cw_sa}/standalone_host_audio.cpp"
        "${_cw_sa}/standalone_host_midi.cpp"
        "${_cw_sa}/standalone_host_features.cpp"
        "${_cw_sa}/standalone_settings.cpp"
        "${_cw_sa}/standalone_audio.cpp"
        "${_cw_sa}/standalone_backends.cpp"
        "${_cw_sa}/standalone_window_hints.cpp"
        "${_cw_sa}/macos/coreaudio_backend.cpp"
        "${_cw_sa}/macos/coremidi_backend.cpp"
    )
    target_include_directories(MUDProduct_sa_lib PUBLIC "${CLAP_WRAPPER_DIR}/src")
    target_link_libraries(MUDProduct_sa_lib PUBLIC
        clap-wrapper-shared-detail
        "-framework AVFoundation" "-framework Foundation" "-framework CoreFoundation"
        "-framework AppKit" "-framework QuartzCore" "-framework CoreAudio" "-framework CoreMIDI"
    )
    target_compile_definitions(MUDProduct_sa_lib PUBLIC
        CLAP_WRAPPER_STANDALONE_URL_SCHEMES=""
        CLAP_WRAPPER_STANDALONE_WINDOW_WIDTH=640
        CLAP_WRAPPER_STANDALONE_WINDOW_HEIGHT=360
        CLAP_WRAPPER_STANDALONE_BACKGROUND_COLOR=0x0d1117
    )
    add_executable(MUDProduct_standalone MACOSX_BUNDLE
        "${CMAKE_CURRENT_SOURCE_DIR}/mud_clap_entry.cpp"
        "${CMAKE_CURRENT_SOURCE_DIR}/standalone_macos_main.mm"
        "${_cw_sa}/macos/AppDelegate.mm"
        "${_cw_sa}/macos/StandaloneFunctions.mm"
    )
    target_link_libraries(MUDProduct_standalone PRIVATE MUDProduct_impl MUDProduct_sa_lib)
    target_compile_definitions(MUDProduct_standalone PRIVATE
        PLUGIN_ID="${MUD_CLAP_ID}"
        PLUGIN_INDEX=0
        STATICALLY_LINKED_CLAP_ENTRY=1
        OUTPUT_NAME="${MUD_NAME}"
    )
    set_target_properties(MUDProduct_standalone PROPERTIES
        BUNDLE_EXTENSION app
        OUTPUT_NAME "${MUD_NAME}"
        MACOSX_BUNDLE_BUNDLE_NAME "${MUD_NAME}"
        MACOSX_BUNDLE_GUI_IDENTIFIER "${MUD_CLAP_ID}.standalone"
        MACOSX_BUNDLE_SHORT_VERSION_STRING "${MUD_PLUGIN_VERSION}"
        MACOSX_BUNDLE_LONG_VERSION_STRING "${MUD_PLUGIN_VERSION}"
        MACOSX_BUNDLE_BUNDLE_VERSION "${MUD_PLUGIN_VERSION}"
        MACOSX_BUNDLE_INFO_PLIST "${CMAKE_CURRENT_SOURCE_DIR}/StandaloneInfo.plist.in"
        RUNTIME_OUTPUT_DIRECTORY "${MUD_ASSETS_DIR}"
    )
endif()

# Install built plugin bundles & standalone into CMAKE_INSTALL_PREFIX.
if(APPLE)
    install(DIRECTORY "${MUD_ASSETS_DIR}/${MUD_NAME}.clap" DESTINATION . USE_SOURCE_PERMISSIONS)
    install(CODE "execute_process(COMMAND /usr/bin/codesign --force --deep --sign - \"\${CMAKE_INSTALL_PREFIX}/${MUD_NAME}.clap\" COMMAND_ERROR_IS_FATAL ANY)")
    if("VST3" IN_LIST MUD_FORMATS)
        install(DIRECTORY "${MUD_ASSETS_DIR}/${MUD_NAME}.vst3" DESTINATION . USE_SOURCE_PERMISSIONS)
        install(CODE "execute_process(COMMAND /usr/bin/codesign --force --deep --sign - \"\${CMAKE_INSTALL_PREFIX}/${MUD_NAME}.vst3\" COMMAND_ERROR_IS_FATAL ANY)")
    endif()
    if("AUV2" IN_LIST MUD_FORMATS)
        install(DIRECTORY "${MUD_ASSETS_DIR}/${MUD_NAME}.component" DESTINATION . USE_SOURCE_PERMISSIONS)
        install(CODE "execute_process(COMMAND /usr/bin/codesign --force --deep --sign - \"\${CMAKE_INSTALL_PREFIX}/${MUD_NAME}.component\" COMMAND_ERROR_IS_FATAL ANY)")
    endif()
    if(MUD_BUILD_STANDALONE)
        install(DIRECTORY "${MUD_ASSETS_DIR}/${MUD_NAME}.app" DESTINATION . USE_SOURCE_PERMISSIONS)
        install(CODE "execute_process(COMMAND /usr/bin/codesign --force --deep --sign - \"\${CMAKE_INSTALL_PREFIX}/${MUD_NAME}.app\" COMMAND_ERROR_IS_FATAL ANY)")
    endif()
elseif(WIN32)
    install(FILES $<TARGET_FILE:MUDProduct_clap> DESTINATION .)
    install(FILES "${kernel}" DESTINATION .)
    if("VST3" IN_LIST MUD_FORMATS)
        install(DIRECTORY "${MUD_ASSETS_DIR}/VST3/${MUD_NAME}.vst3" DESTINATION . USE_SOURCE_PERMISSIONS)
        install(FILES "${kernel}" DESTINATION "${MUD_NAME}.vst3/Contents/x86_64-win")
    endif()
    if(MUD_BUILD_STANDALONE)
        install(TARGETS MUDProduct_standalone RUNTIME DESTINATION .)
    endif()
else()
    install(FILES "${MUD_ASSETS_DIR}/${MUD_NAME}.clap" DESTINATION .)
    if("VST3" IN_LIST MUD_FORMATS)
        install(DIRECTORY "${MUD_ASSETS_DIR}/${MUD_NAME}.vst3" DESTINATION . USE_SOURCE_PERMISSIONS)
    endif()
    if(MUD_BUILD_STANDALONE)
        install(TARGETS MUDProduct_standalone RUNTIME DESTINATION .)
    endif()
endif()

# Lean JUCE-free CLAP smoke validator (optional build target).
option(MUD_BUILD_CLAP_PROBE "Build the JUCE-free CLAP smoke probe" ON)
if(MUD_BUILD_CLAP_PROBE)
    add_executable(mud-clap-probe "${CMAKE_CURRENT_SOURCE_DIR}/probe.c")
    set_target_properties(mud-clap-probe PROPERTIES C_STANDARD 11)
    target_link_libraries(mud-clap-probe PRIVATE clap)
    if(UNIX AND NOT APPLE)
        target_link_libraries(mud-clap-probe PRIVATE dl m)
    elseif(APPLE)
        target_link_libraries(mud-clap-probe PRIVATE m)
    endif()
endif()
