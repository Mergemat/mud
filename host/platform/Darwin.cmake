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

if(TARGET MUDProduct_AAX)
    foreach(entry CanUnloadNow GetClassFactory GetSDKVersion RegisterComponent RegisterPlugin Shutdown Startup)
        target_link_options(MUDProduct_AAX PRIVATE "LINKER:-exported_symbol,_ACF${entry}")
    endforeach()
endif()

# Ninja invokes the linker directly. Its signature covers the Mach-O file
# alone. Seal the finished bundles, including the app's resources, like JUCE
# already does for VST3. Xcode manages its own signing identities.
if(NOT CMAKE_GENERATOR STREQUAL "Xcode")
    find_program(MUD_CODESIGN codesign REQUIRED)
    foreach(target MUDProduct_AU MUDProduct_Standalone)
        add_custom_command(TARGET ${target} POST_BUILD
            COMMAND "${MUD_CODESIGN}" --force --sign - --timestamp=none "$<TARGET_BUNDLE_DIR:${target}>"
            COMMAND "${MUD_CODESIGN}" --verify --strict "$<TARGET_BUNDLE_DIR:${target}>"
            VERBATIM)
    endforeach()
endif()
