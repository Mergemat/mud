#pragma once

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

// Clean `clap_plugin_gui` callback vtable for Track 2's Blood RGBA UI and
// 3-OS window shims (macOS NSView / Windows HWND / Linux X11).
// When no UI callbacks are registered (`attached == 0`), the CLAP host runs
// cleanly in headless mode (`get_extension(CLAP_EXT_GUI)` returns NULL).

typedef struct mud_gui_callbacks {
    uint32_t attached;
    uint32_t default_width;
    uint32_t default_height;
    uint32_t resizable;
    void* user_data;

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
} mud_gui_callbacks_t;

// Factory hook for Track 2: called when a plugin instance creates its GUI.
typedef bool (*mud_gui_factory_fn)(
    uint64_t plugin_handle,
    const uint8_t* editor_json,
    size_t editor_json_len,
    mud_gui_callbacks_t* out_callbacks
);

// Register a global GUI factory before or during plugin initialization.
void mud_gui_set_factory(mud_gui_factory_fn factory);

// Optional direct access to embedded `editor.json` and `presets.json`.
const uint8_t* mud_embedded_editor_data(size_t* out_len);
const uint8_t* mud_embedded_presets_data(size_t* out_len);

#ifdef __cplusplus
}
#endif
