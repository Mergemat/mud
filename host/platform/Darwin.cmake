target_link_libraries(MUDProduct PRIVATE "-framework Accelerate")
if(MUD_SHADER)
    set_source_files_properties(MUDHost.cpp PROPERTIES LANGUAGE OBJCXX)
    set_property(SOURCE MUDHost.cpp APPEND PROPERTY COMPILE_OPTIONS "-fno-objc-arc")
    target_compile_definitions(MUDProduct PRIVATE MUD_SHADER=1)
    target_link_libraries(MUDProduct PRIVATE "-framework Metal" "-framework IOSurface")
endif()

# Only the shared-code target can reuse JUCE implementation objects. All
# format wrappers, their definitions and their linked images stay local.
if(MUD_SHARED AND CMAKE_GENERATOR STREQUAL "Ninja")
    foreach(lang C CXX OBJC OBJCXX)
        if(CMAKE_${lang}_COMPILER_ID STREQUAL "AppleClang")
            set_property(TARGET MUDProduct PROPERTY ${lang}_COMPILER_LAUNCHER
                "/bin/bash;${CMAKE_CURRENT_LIST_DIR}/cache-juce.sh;${MUD_SHARED};${JUCE_MODULES_DIR}")
        endif()
    endforeach()
endif()

# Preserve exported format entry points and drop unused static module code.
foreach(wrapper AU VST3 Standalone)
    target_link_options(MUDProduct_${wrapper} PRIVATE "LINKER:-dead_strip,-dead_strip_dylibs,-x")
endforeach()

# A host can carry another copy of JUCE. Exporting C++ weak symbols lets
# the loader merge code that refers to different per-image static data,
# which can crash an editor as soon during event dispatch.
target_link_options(MUDProduct_VST3 PRIVATE
    "LINKER:-exported_symbol,_GetPluginFactory"
    "LINKER:-exported_symbol,_bundleEntry"
    "LINKER:-exported_symbol,_bundleExit")
target_link_options(MUDProduct_AU PRIVATE "LINKER:-exported_symbol,_MudA${MUD_CODE}AUFactory")

if(TARGET MUDProduct_AAX)
    foreach(entry CanUnloadNow GetClassFactory GetSDKVersion RegisterComponent RegisterPlugin Shutdown Startup)
        target_link_options(MUDProduct_AAX PRIVATE "LINKER:-exported_symbol,_ACF${entry}")
    endforeach()
endif()

# The linker only signs Mach-O images. Sign the entire bundle after JUCE
# finishes writing resources, including the VST3 moduleinfo.json manifest.
# Xcode manages its own signing identities.
if(NOT CMAKE_GENERATOR STREQUAL "Xcode")
    find_program(MUD_CODESIGN codesign REQUIRED)
    foreach(target MUDProduct_AU MUDProduct_Standalone MUDProduct_VST3)
        add_custom_command(TARGET ${target} POST_BUILD
            COMMAND "${MUD_CODESIGN}" --force --sign - --timestamp=none "$<TARGET_BUNDLE_DIR:${target}>"
            COMMAND "${MUD_CODESIGN}" --verify --strict "$<TARGET_BUNDLE_DIR:${target}>"
            VERBATIM)
    endforeach()
endif()
