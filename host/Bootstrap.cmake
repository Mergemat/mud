cmake_minimum_required(VERSION 3.22)
if(NOT MUD_TOOLS)
    message(FATAL_ERROR "Set MUD_TOOLS to the SDK cache directory")
endif()
get_filename_component(tools "${MUD_TOOLS}" ABSOLUTE)
file(MAKE_DIRECTORY "${tools}")
file(LOCK "${tools}/bootstrap.lock" TIMEOUT 180)

# Extract only verified archives. Publish each dependency after extraction
# finishes so an interrupted bootstrap can be retried.
function(fetch name url sha path entry)
    set(dest "${tools}/${name}")
    if(EXISTS "${dest}/${entry}" AND EXISTS "${dest}/.mud-${sha}")
        return()
    endif()
    string(RANDOM LENGTH 8 id)
    set(tmp "${tools}/.mud-fetch-${id}")
    file(MAKE_DIRECTORY "${tmp}/tree")
    file(DOWNLOAD "${url}" "${tmp}/archive" EXPECTED_HASH "SHA256=${sha}" TLS_VERIFY ON)
    file(ARCHIVE_EXTRACT INPUT "${tmp}/archive" DESTINATION "${tmp}/tree")
    set(source "${tmp}/tree/${path}")
    if(NOT EXISTS "${source}/${entry}")
        message(FATAL_ERROR "Missing ${entry} in ${name} archive")
    endif()
    file(TOUCH "${source}/.mud-${sha}")
    if(EXISTS "${dest}")
        # Preserve pre-existing SDK checkouts, including older unmanaged installs.
        file(RENAME "${dest}" "${dest}.previous-${id}")
    endif()
    file(RENAME "${source}" "${dest}")
    file(REMOVE_RECURSE "${tmp}")
endfunction()

set(rev 677fe413279636cbd764e2a4a1b9a266e390c489)
fetch(JUCE "https://codeload.github.com/juce-framework/JUCE/tar.gz/${rev}"
    74c68b885860506b2289a5a3fded557c53ed21aeeb6bde9d505304618b8c5f53
    "JUCE-${rev}" CMakeLists.txt)
set(pluginval "https://github.com/Tracktion/pluginval/releases/download/v1.0.4/pluginval")
if(WIN32)
    fetch(Microsoft.Web.WebView2
        "https://api.nuget.org/v3-flatcontainer/microsoft.web.webview2/1.0.3485.44/microsoft.web.webview2.1.0.3485.44.nupkg"
        bc09150b179246ac90189649b13be8e6b11b3ac200e817e18df106e1f3cf489e
        "" build/native/x64/WebView2LoaderStatic.lib)
    fetch(pluginval "${pluginval}_Windows.zip"
        c08e61ce3b96db41636f8ec7e76f4c7e2c13ebdac7fa1b5a1f52b4f32ec715ab
        "" pluginval.exe)
elseif(APPLE)
    fetch(pluginval "${pluginval}_macOS.zip"
        3c4c533bda0c5059eea3ddaea752d757ee2025041f0f47e6bcb0e87f6082b29f
        "" pluginval.app/Contents/MacOS/pluginval)
elseif(NOT MUD_LINUX_ARM)
    fetch(pluginval "${pluginval}_Linux.zip"
        c01c49d8063965c4c2dea8324468336768f5c9139e0b1caebde14c2400b55352
        "" pluginval)
else()
    # Upstream publishes Linux pluginval for x86-64 only.
    execute_process(COMMAND "${CMAKE_COMMAND}" -S "${CMAKE_CURRENT_LIST_DIR}/probe"
        -B "${tools}/probe" -G Ninja "-DJUCE_DIR=${tools}/JUCE" -DCMAKE_BUILD_TYPE=Release
        COMMAND_ERROR_IS_FATAL ANY)
    execute_process(COMMAND "${CMAKE_COMMAND}" --build "${tools}/probe" --parallel 2
        COMMAND_ERROR_IS_FATAL ANY)
endif()
