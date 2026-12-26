# Release packaging only. Installed MUD builds never run this script.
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
function(stage name filename url sha path entry)
    if(DEFINED ENV{MUD_SDK_ARCHIVES} AND NOT "$ENV{MUD_SDK_ARCHIVES}" STREQUAL "")
        set(archive "$ENV{MUD_SDK_ARCHIVES}/${filename}")
        file(SHA256 "${archive}" actual)
        if(NOT "${actual}" STREQUAL "${sha}")
            message(FATAL_ERROR "Invalid SHA256 for ${filename}")
        endif()
    else()
        set(archive "${tmp}/${filename}")
        message(STATUS "Downloading ${filename} for the MUD kit")
        file(DOWNLOAD "${url}" "${archive}" EXPECTED_HASH "SHA256=${sha}" TLS_VERIFY ON SHOW_PROGRESS)
    endif()
    file(ARCHIVE_EXTRACT INPUT "${archive}" DESTINATION "${tmp}/${name}")
    set(source "${tmp}/${name}/${path}")
    if(NOT EXISTS "${source}/${entry}")
        message(FATAL_ERROR "Missing ${entry} in ${name} archive")
    endif()
    file(RENAME "${source}" "${tmp}/sdk/${name}")
endfunction()

set(rev 677fe413279636cbd764e2a4a1b9a266e390c489)
stage(JUCE JUCE.tar.gz "https://codeload.github.com/juce-framework/JUCE/tar.gz/${rev}"
    74c68b885860506b2289a5a3fded557c53ed21aeeb6bde9d505304618b8c5f53
    "JUCE-${rev}" CMakeLists.txt)
set(pluginval "https://github.com/Tracktion/pluginval/releases/download/v1.0.4/pluginval")
if(CMAKE_HOST_SYSTEM_NAME STREQUAL "Linux")
    execute_process(COMMAND uname -m OUTPUT_VARIABLE arch OUTPUT_STRIP_TRAILING_WHITESPACE
        COMMAND_ERROR_IS_FATAL ANY)
endif()
if(WIN32)
    stage(pluginval pluginval_Windows.zip "${pluginval}_Windows.zip"
        c08e61ce3b96db41636f8ec7e76f4c7e2c13ebdac7fa1b5a1f52b4f32ec715ab
        "" pluginval.exe)
elseif(APPLE)
    stage(pluginval pluginval_macOS.zip "${pluginval}_macOS.zip"
        3c4c533bda0c5059eea3ddaea752d757ee2025041f0f47e6bcb0e87f6082b29f
        "" pluginval.app/Contents/MacOS/pluginval)
elseif(arch MATCHES "^(aarch64|arm64)$")
    # Upstream publishes Linux pluginval for x86-64 only.
    execute_process(COMMAND "${CMAKE_COMMAND}" -S "${CMAKE_CURRENT_LIST_DIR}/../host/probe"
        -B "${tmp}/build" -G Ninja "-DJUCE_DIR=${tmp}/sdk/JUCE" -DCMAKE_BUILD_TYPE=Release
        COMMAND_ERROR_IS_FATAL ANY)
    execute_process(COMMAND "${CMAKE_COMMAND}" --build "${tmp}/build" --parallel 2
        COMMAND_ERROR_IS_FATAL ANY)
    file(COPY "${tmp}/build/mud-probe" DESTINATION "${tmp}/sdk/probe" USE_SOURCE_PERMISSIONS)
else()
    stage(pluginval pluginval_Linux.zip "${pluginval}_Linux.zip"
        c01c49d8063965c4c2dea8324468336768f5c9139e0b1caebde14c2400b55352
        "" pluginval)
endif()
file(RENAME "${tmp}/sdk" "${sdk}")
file(REMOVE_RECURSE "${tmp}")
