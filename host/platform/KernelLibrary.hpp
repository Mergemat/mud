#pragma once
#include <juce_core/juce_core.h>
#include <stdexcept>

namespace mud {
// Resolve only the DLL next to the loaded module. A DAW's working directory,
// application directory and PATH are unrelated to the installed VST3 bundle.
class KernelLibrary {
    static juce::DynamicLibrary& sharedLibrary() {
        // Blood cdylib DLLs register process-level runtime/TLS handlers on
        // Windows; keep the kernel DLL mapped until process exit.
        static auto* instance = new juce::DynamicLibrary(path());
        return *instance;
    }

    template <typename Function>
    Function bind(const char* symbol) {
        auto address = sharedLibrary().getFunction(symbol);
        if (!address) throw std::runtime_error(std::string("Missing DSP export: ") + symbol);
        return reinterpret_cast<Function>(address);
    }

    static juce::String path() {
        return juce::File::getSpecialLocation(juce::File::currentExecutableFile)
            .getSiblingFile(MUD_KERNEL_DLL).getFullPathName();
    }

protected:
    KernelLibrary() = default;
    #define MUD_BIND(symbol) decltype(&::symbol) symbol = bind<decltype(&::symbol)>(#symbol)
    MUD_BIND(mud_kernel_latency);
    MUD_BIND(mud_kernel_max_latency);
    MUD_BIND(mud_kernel_current_latency);
    MUD_BIND(mud_kernel_create);
    MUD_BIND(mud_kernel_destroy);
    MUD_BIND(mud_kernel_reset);
    MUD_BIND(mud_kernel_set_offline);
    MUD_BIND(mud_kernel_set_tempo);
    MUD_BIND(mud_kernel_set_midi);
    MUD_BIND(mud_kernel_note_level);
    MUD_BIND(mud_kernel_observations);
    MUD_BIND(mud_kernel_midi_out);
    MUD_BIND(mud_kernel_reset_midi_out);
    MUD_BIND(mud_kernel_process);
    #undef MUD_BIND
};
}
