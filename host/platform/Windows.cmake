if(NOT MUD_KERNEL MATCHES "^mud_[a-f0-9]+[.]dll$")
    message(FATAL_ERROR "Export the Windows DSP with mud portable on Windows")
endif()
target_compile_options(MUDProduct PRIVATE /utf-8 /bigobj)
target_compile_definitions(MUDProduct PRIVATE MUD_KERNEL_DLL="${MUD_KERNEL}")
if(webview2)
    target_compile_definitions(MUDProduct PUBLIC JUCE_USE_WIN_WEBVIEW2_WITH_STATIC_LINKING=1)
endif()

# The DSP travels with each module. Its content-based name also keeps different
# standalone products independent when they are installed in the same folder.
foreach(format IN LISTS formats)
    set(target MUDProduct_${format})
    set_property(TARGET ${target} APPEND PROPERTY LINK_DEPENDS "${kernel}")
    add_custom_command(TARGET ${target} POST_BUILD
        COMMAND "${CMAKE_COMMAND}" -E copy_if_different "${kernel}" "$<TARGET_FILE_DIR:${target}>"
        VERBATIM)
endforeach()
install(FILES "${kernel}" DESTINATION .)
