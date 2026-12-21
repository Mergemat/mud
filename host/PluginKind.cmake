set(MUD_FORMAT VST3_CATEGORIES Fx)
if(MUD_KIND STREQUAL "instrument")
    set(MUD_FORMAT IS_SYNTH TRUE VST3_CATEGORIES Instrument Synth)
elseif(MUD_KIND STREQUAL "generator")
    set(MUD_FORMAT IS_SYNTH TRUE AU_MAIN_TYPE kAudioUnitType_Generator VST3_CATEGORIES Fx Generator)
elseif(MUD_KIND STREQUAL "analyzer")
    set(MUD_FORMAT VST3_CATEGORIES Fx Analyzer)
endif()

# Both exporters use the same identity and wrapper settings. JUCE 8 includes
# the AAX SDK. The CLAP extension and its submodules are pinned by the CLI.
set(MUD_EXTRA_FORMATS "")
if(MUD_AAX)
    if(NOT (APPLE OR WIN32))
        message(FATAL_ERROR "AAX requires macOS or Windows")
    endif()
    list(APPEND MUD_EXTRA_FORMATS AAX)
endif()

function(mud_add_clap code)
    if(MUD_CLAP_EXTENSIONS)
        add_subdirectory("${MUD_CLAP_EXTENSIONS}" clap-juce EXCLUDE_FROM_ALL)
        set(features audio-effect)
        if(MUD_KIND STREQUAL "instrument" OR MUD_KIND STREQUAL "generator")
            set(features instrument)
        elseif(MUD_KIND STREQUAL "analyzer")
            list(APPEND features analyzer)
        endif()
        clap_juce_extensions_plugin(TARGET MUDProduct
            CLAP_ID "audio.mud.fx.${code}"
            CLAP_FEATURES ${features}
            CLAP_PROCESS_EVENTS_RESOLUTION_SAMPLES 1)
        add_dependencies(MUDProduct_All MUDProduct_CLAP)
        if(APPLE)
            target_link_options(MUDProduct_CLAP PRIVATE "LINKER:-exported_symbol,_clap_entry")
        endif()
    endif()
endfunction()
