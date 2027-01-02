#pragma once

#include "mud_clap_abi.h"
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

// Host services passed by `mud_clap_shim.c` into the concrete `CLAP_EXT_GUI` bridge.
// Every method is thread-safe (wait-free on the hot path or synchronized against
// the CLAP audio thread).
typedef struct mud_gui_host {
    void*       host_ctx;
    const char* plugin_id;
    const char* plugin_name;

    uint64_t (*get_params_json)(void* host_ctx, uint8_t* out_buf, size_t out_cap);
    double   (*get_param_plain)(void* host_ctx, uint32_t param_index);
    void     (*set_param_begin)(void* host_ctx, uint32_t param_index);
    void     (*set_param_value)(void* host_ctx, uint32_t param_index, double plain_value);
    void     (*set_param_end)(void* host_ctx, uint32_t param_index);
    size_t   (*get_preset_catalog_json)(void* host_ctx, uint8_t* out_buf, size_t out_cap);
    int32_t  (*preset_action)(
        void*       host_ctx,
        const char* action,
        const char* arg,
        uint8_t*    out_buf,
        size_t      out_cap,
        uint64_t*   out_len
    );
    int32_t  (*get_analysis_snapshot)(void* host_ctx, MudClapAnalysisOut* out_snap);
    uint32_t (*read_telemetry)(void* host_ctx, float* out_buf, size_t max_count);
    int32_t  (*request_resize)(void* host_ctx, uint32_t width, uint32_t height);
    void*    (*resolve_blood_symbol)(const char* sym_name);
} mud_gui_host_t;

// Concrete `clap_plugin_gui` callback vtable connecting `host/clap` to
// `pkg/mud_ui` + `host/ui/` 3-OS embedded child-view shims.
typedef struct mud_gui_callbacks {
    uint32_t attached;
    uint32_t default_width;
    uint32_t default_height;
    uint32_t resizable;
    void*    user_data;

    bool (*is_api_supported)(void* user_data, const char* api, bool is_floating);
    bool (*get_size)(void* user_data, uint32_t* width, uint32_t* height);
    bool (*can_resize)(void* user_data);
    bool (*set_size)(void* user_data, uint32_t width, uint32_t height);
    bool (*set_scale)(void* user_data, double scale);
    bool (*set_parent)(void* user_data, const char* api, void* native_handle);
    bool (*show)(void* user_data);
    bool (*hide)(void* user_data);
    void (*destroy)(void* user_data);
    void (*on_timer)(void* user_data);
    void (*notify_params_changed)(void* user_data);
    void (*notify_presets_changed)(void* user_data);
} mud_gui_callbacks_t;

// Factory hook called when a plugin instance creates its `CLAP_EXT_GUI`.
typedef bool (*mud_gui_factory_fn)(
    uint64_t              plugin_handle,
    const mud_gui_host_t* gui_host,
    const uint8_t*        editor_json,
    size_t                editor_json_len,
    mud_gui_callbacks_t*  out_callbacks
);

// Register a global GUI factory before or during plugin initialization.
void mud_gui_set_factory(mud_gui_factory_fn factory);

// Built-in `pkg/mud_ui` + `host/ui/` bridge registration (invoked by `mud_clap_entry_init`).
void mud_gui_bridge_register(void);

// Optional hook supplying up to 64 custom shader uniforms (`u.custom[64]`) per frame.
// Returns number of floats written (<= max_count). Unwritten slots remain zeroed.
typedef uint32_t (*mud_gui_custom_uniforms_fn)(
    uint64_t ui_handle,
    float*   out_custom,
    uint32_t max_count,
    void*    user_data
);
void mud_gui_set_custom_uniforms_hook(mud_gui_custom_uniforms_fn fn, void* user_data);

// Optional direct access to embedded `editor.json` and `presets.json`.
const uint8_t* mud_embedded_editor_data(size_t* out_len);
const uint8_t* mud_embedded_presets_data(size_t* out_len);

#ifdef __cplusplus
}
#endif
