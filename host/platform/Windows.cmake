if(NOT MUD_KERNEL STREQUAL "mud_${MUD_NAME}_${MUD_CODE}.dll")
    message(FATAL_ERROR "Export the Windows DSP with mud portable on Windows")
endif()
target_compile_options(MUDProduct PRIVATE /utf-8 /bigobj)
target_compile_definitions(MUDProduct PRIVATE MUD_KERNEL_DLL="${MUD_KERNEL}")
if(webview2)
    target_compile_definitions(MUDProduct PUBLIC JUCE_USE_WIN_WEBVIEW2_WITH_STATIC_LINKING=1)
endif()

# A DSP-only edit can leave all C++ inputs unchanged. Stage the DLL even
# on incremental builds that skip the linker and its POST_BUILD commands.
foreach(format IN LISTS formats)
    set(target MUDProduct_${format})
    set(folder "$<TARGET_FILE_DIR:${target}>")
    add_custom_target(${target}_DSP
        COMMAND "${CMAKE_COMMAND}" -E make_directory "${folder}"
        COMMAND "${CMAKE_COMMAND}" -E copy_if_different "${kernel}" "${folder}"
        DEPENDS "${kernel}"
        VERBATIM)
    add_dependencies(${target} ${target}_DSP)
endforeach()
install(FILES "${kernel}" DESTINATION .)
