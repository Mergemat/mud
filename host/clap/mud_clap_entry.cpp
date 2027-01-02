// Minimal CLAP entry point compiled per format by clap-wrapper's `make_clapfirst_plugins`.

#include <clap/clap.h>
#include "mud_clap_abi.h"

extern "C" {
#ifdef __GNUC__
#pragma GCC diagnostic push
#pragma GCC diagnostic ignored "-Wattributes"
#endif

const CLAP_EXPORT struct clap_plugin_entry clap_entry = {
    CLAP_VERSION,
    mud_clap_entry_init,
    mud_clap_entry_deinit,
    mud_clap_entry_get_factory
};

#ifdef __GNUC__
#pragma GCC diagnostic pop
#endif
}
