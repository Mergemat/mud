# Release packaging only. Installed MUD builds never run this script.
# Stages the JUCE-free MIT CLAP + clap-wrapper desktop plugin SDK.
cmake_minimum_required(VERSION 3.22)
if(NOT MUD_SDK)
    message(FATAL_ERROR "Set MUD_SDK to the new SDK directory")
endif()
get_filename_component(sdk "${MUD_SDK}" ABSOLUTE)
if(EXISTS "${sdk}")
    message(FATAL_ERROR "Refusing to replace existing SDK at ${sdk}")
endif()
string(RANDOM LENGTH 12 id)
set(tmp "${sdk}.stage-${id}")
file(MAKE_DIRECTORY "${tmp}/sdk")

# A local archive directory supports fully offline packaging. Check the same
# pinned digest whether the archive comes from disk or from the release URL.
function(stage dest_rel filename url sha path entry)
    if(DEFINED ENV{MUD_SDK_ARCHIVES} AND NOT "$ENV{MUD_SDK_ARCHIVES}" STREQUAL "")
        set(cached_archive "$ENV{MUD_SDK_ARCHIVES}/${filename}")
        if(EXISTS "${cached_archive}")
            set(archive "${cached_archive}")
            file(SHA256 "${archive}" actual)
            if(NOT "${actual}" STREQUAL "${sha}")
                message(FATAL_ERROR "Invalid SHA256 for ${filename}: got ${actual}, expected ${sha}")
            endif()
        else()
            file(MAKE_DIRECTORY "$ENV{MUD_SDK_ARCHIVES}")
            set(archive "${tmp}/${filename}")
            message(STATUS "Downloading ${filename} for the MUD SDK")
            file(DOWNLOAD "${url}" "${archive}" EXPECTED_HASH "SHA256=${sha}" TLS_VERIFY ON SHOW_PROGRESS)
            set(cached_tmp "${cached_archive}.tmp-${id}")
            file(COPY_FILE "${archive}" "${cached_tmp}")
            file(RENAME "${cached_tmp}" "${cached_archive}")
        endif()
    else()
        set(archive "${tmp}/${filename}")
        message(STATUS "Downloading ${filename} for the MUD SDK")
        file(DOWNLOAD "${url}" "${archive}" EXPECTED_HASH "SHA256=${sha}" TLS_VERIFY ON SHOW_PROGRESS)
    endif()
    string(REPLACE "/" "_" safe_name "${dest_rel}")
    file(ARCHIVE_EXTRACT INPUT "${archive}" DESTINATION "${tmp}/extract_${safe_name}")
    if(path STREQUAL "")
        set(source "${tmp}/extract_${safe_name}")
    else()
        set(source "${tmp}/extract_${safe_name}/${path}")
    endif()
    if(NOT EXISTS "${source}/${entry}")
        message(FATAL_ERROR "Missing ${entry} in ${filename} archive")
    endif()
    set(dest "${tmp}/sdk/${dest_rel}")
    get_filename_component(parent "${dest}" DIRECTORY)
    file(MAKE_DIRECTORY "${parent}")
    if(EXISTS "${dest}")
        file(REMOVE_RECURSE "${dest}")
    endif()
    file(RENAME "${source}" "${dest}")
endfunction()

# MIT CLAP v1.2.11
stage(clap clap-1.2.11.tar.gz
    "https://codeload.github.com/free-audio/clap/tar.gz/refs/tags/1.2.11"
    a107b95a7a3e2f5aed661f2774cd0d49e4e7f8e340c33819606a1101aa700a14
    "clap-1.2.11" include/clap/clap.h)

# MIT clap-wrapper v0.18.0
stage(clap-wrapper clap-wrapper-v0.18.0.tar.gz
    "https://codeload.github.com/free-audio/clap-wrapper/tar.gz/refs/tags/v0.18.0"
    24bae598b519129869c530f8e3222e0cc8363382379da0716d3c3b81a3f74216
    "clap-wrapper-0.18.0" CMakeLists.txt)

# MIT Steinberg VST3 SDK v3.8.0_build_66 (core modules only, no vstgui/docs)
set(vst3_tag "v3.8.0_build_66")
stage(vst3sdk vst3sdk-${vst3_tag}.tar.gz
    "https://codeload.github.com/steinbergmedia/vst3sdk/tar.gz/refs/tags/${vst3_tag}"
    d93c12077d848977d4d397c8ab6721c4b4966223a7707bfe6519aa419c396af4
    "vst3sdk-3.8.0_build_66" CMakeLists.txt)
stage(vst3sdk/base vst3_base-${vst3_tag}.tar.gz
    "https://codeload.github.com/steinbergmedia/vst3_base/tar.gz/refs/tags/${vst3_tag}"
    001ef3dccf89505ee624766c8140c6c845fbd214460e02ea16145db29f1e2ed6
    "vst3_base-3.8.0_build_66" source/fobject.cpp)
stage(vst3sdk/cmake vst3_cmake-${vst3_tag}.tar.gz
    "https://codeload.github.com/steinbergmedia/vst3_cmake/tar.gz/refs/tags/${vst3_tag}"
    7e252775d662f13f5ecf7671e44db947f793767926d87b3d482391e9a76406b4
    "vst3_cmake-3.8.0_build_66" modules/SMTG_PlatformToolset.cmake)
stage(vst3sdk/pluginterfaces vst3_pluginterfaces-${vst3_tag}.tar.gz
    "https://codeload.github.com/steinbergmedia/vst3_pluginterfaces/tar.gz/refs/tags/${vst3_tag}"
    c922f0a35f2c093dfcb24ccd95282e70d00cc2de42fc0c8ac1577398ffe7b6d4
    "vst3_pluginterfaces-3.8.0_build_66" vst/ivstaudioprocessor.h)
stage(vst3sdk/public.sdk vst3_public_sdk-${vst3_tag}.tar.gz
    "https://codeload.github.com/steinbergmedia/vst3_public_sdk/tar.gz/refs/tags/${vst3_tag}"
    83b64e6666a54a35a2292a73ef35048b6d0dadd5e50a22cb437ac4cfb69ba81f
    "vst3_public_sdk-3.8.0_build_66" source/vst/vstaudioeffect.cpp)

if(APPLE)
    # Apple AudioUnitSDK 1.1.0 (BSD-3-Clause) for AUv2 (.component)
    stage(AudioUnitSDK AudioUnitSDK-1.1.0.tar.gz
        "https://codeload.github.com/apple/AudioUnitSDK/tar.gz/refs/tags/AudioUnitSDK-1.1.0"
        32ab1f612f53c5c97148c83cb4efe4b303c51940e7aedb34f50a14745c87535f
        "AudioUnitSDK-AudioUnitSDK-1.1.0" src/AudioUnitSDK/AUBase.cpp)
elseif(WIN32)
    # MIT Windows Implementation Library (WIL) for Windows Standalone
    stage(wil wil-v1.0.240803.1.tar.gz
        "https://codeload.github.com/microsoft/wil/tar.gz/refs/tags/v1.0.240803.1"
        39910ab105c6df345e4018a2b61dfbc909a8816c971a3d2cebbefa1f8c481cc6
        "wil-1.0.240803.1" include/wil/common.h)
elseif(CMAKE_HOST_SYSTEM_NAME STREQUAL "Linux")
    # MIT RtAudio & RtMidi for Linux Standalone
    stage(rtaudio rtaudio-6.0.1.tar.gz
        "https://codeload.github.com/thestk/rtaudio/tar.gz/refs/tags/6.0.1"
        7206c8b6cee43b474f43d64988fefaadfdcfc4264ed38d8de5f5d0e6ddb0a123
        "rtaudio-6.0.1" RtAudio.h)
    stage(rtmidi rtmidi-6.0.0.tar.gz
        "https://codeload.github.com/thestk/rtmidi/tar.gz/refs/tags/6.0.0"
        ef7bcda27fee6936b651c29ebe9544c74959d0b1583b716ce80a1c6fea7617f0
        "rtmidi-6.0.0" RtMidi.h)
endif()

# Optional VST3 validator (pluginval v1.0.4)
set(pluginval "https://github.com/Tracktion/pluginval/releases/download/v1.0.4/pluginval")
if(CMAKE_HOST_SYSTEM_NAME STREQUAL "Linux")
    execute_process(COMMAND uname -m OUTPUT_VARIABLE arch OUTPUT_STRIP_TRAILING_WHITESPACE
        COMMAND_ERROR_IS_FATAL ANY)
endif()
if(NOT MUD_SKIP_PLUGINVAL)
    if(WIN32)
        stage(pluginval pluginval_Windows.zip "${pluginval}_Windows.zip"
            c08e61ce3b96db41636f8ec7e76f4c7e2c13ebdac7fa1b5a1f52b4f32ec715ab
            "" pluginval.exe)
    elseif(APPLE)
        stage(pluginval pluginval_macOS.zip "${pluginval}_macOS.zip"
            3c4c533bda0c5059eea3ddaea752d757ee2025041f0f47e6bcb0e87f6082b29f
            "" pluginval.app/Contents/MacOS/pluginval)
    elseif(NOT arch MATCHES "^(aarch64|arm64)$")
        stage(pluginval pluginval_Linux.zip "${pluginval}_Linux.zip"
            c01c49d8063965c4c2dea8324468336768f5c9139e0b1caebde14c2400b55352
            "" pluginval)
    endif()
endif()

file(RENAME "${tmp}/sdk" "${sdk}")
file(REMOVE_RECURSE "${tmp}")
