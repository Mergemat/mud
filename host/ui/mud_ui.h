#ifndef MUD_UI_H
#define MUD_UI_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* Canonical framebuffer format produced by mud_ui_tick_and_render:
 * Premultiplied RGBA8 (4 bytes/pixel: R, G, B, A). */
#define MUD_UI_PIXEL_FORMAT_RGBA8_PREMUL 0
#define MUD_UI_PIXEL_FORMAT_BGRA8_PREMUL 1

/* Preset chrome bar height in logical pixels (always automatically prepended at top). */
#define MUD_UI_PRESET_BAR_HEIGHT 36

/* Mouse event kinds */
#define MUD_UI_MOUSE_MOVE  0
#define MUD_UI_MOUSE_DOWN  1
#define MUD_UI_MOUSE_UP    2
#define MUD_UI_MOUSE_WHEEL 3
#define MUD_UI_MOUSE_LEAVE 4

/* Mouse buttons */
#define MUD_UI_BUTTON_LEFT   0
#define MUD_UI_BUTTON_RIGHT  1
#define MUD_UI_BUTTON_MIDDLE 2

/* Key event kinds */
#define MUD_UI_KEY_EVENT_DOWN 0
#define MUD_UI_KEY_EVENT_UP   1
#define MUD_UI_KEY_EVENT_TEXT 2

/* Platform-independent key codes */
#define MUD_UI_KEY_NONE      0
#define MUD_UI_KEY_BACKSPACE 8
#define MUD_UI_KEY_TAB       9
#define MUD_UI_KEY_ENTER     13
#define MUD_UI_KEY_ESCAPE    27
#define MUD_UI_KEY_SPACE     32
#define MUD_UI_KEY_DELETE    127
#define MUD_UI_KEY_LEFT      256
#define MUD_UI_KEY_RIGHT     257
#define MUD_UI_KEY_UP        258
#define MUD_UI_KEY_DOWN      259
#define MUD_UI_KEY_HOME      260
#define MUD_UI_KEY_END       261
#define MUD_UI_KEY_PAGE_UP   262
#define MUD_UI_KEY_PAGE_DOWN 263

/* Modifier bitmask */
#define MUD_UI_MOD_SHIFT 1u
#define MUD_UI_MOD_CTRL  2u
#define MUD_UI_MOD_ALT   4u
#define MUD_UI_MOD_META  8u

typedef struct MudUiMouseEvent {
    int32_t kind;
    int32_t button;
    double  x;
    double  y;
    double  wheel_dx;
    double  wheel_dy;
    int32_t clicks;
    uint32_t mods;
} MudUiMouseEvent;

typedef struct MudUiKeyEvent {
    int32_t  kind;
    int32_t  key_code;
    uint32_t mods;
    uint32_t text_len;
    uint8_t  text_utf8[32];
} MudUiKeyEvent;

typedef struct MudUiDirtyRect {
    int32_t x;
    int32_t y;
    int32_t width;
    int32_t height;
    int32_t changed;
} MudUiDirtyRect;

typedef struct MudUiAnalysisHeader {
    int32_t live;
    int32_t has_in_corr;
    int32_t in_mono_null;
    int32_t has_out_corr;
    int32_t out_mono_null;
    uint32_t bin_count;
    uint32_t tap_count;
    double  sample_rate;
    float   in_rms;
    float   in_rms_l;
    float   in_rms_r;
    float   in_peak;
    float   in_peak_l;
    float   in_peak_r;
    float   in_corr;
    float   in_mono_loss;
    float   in_peak_hz;
    float   out_rms;
    float   out_rms_l;
    float   out_rms_r;
    float   out_peak;
    float   out_peak_l;
    float   out_peak_r;
    float   out_corr;
    float   out_mono_loss;
    float   out_peak_hz;
} MudUiAnalysisHeader;

/* Host callbacks supplied by the plugin host (e.g. CLAP GUI / standalone).
 * Any callback pointer may be NULL if unused. */
typedef struct MudUiHostCallbacks {
    void* user_data;
    double   (*get_param)(void* user_data, uint32_t param_index);
    void     (*set_param_begin)(void* user_data, uint32_t param_index);
    void     (*set_param_value)(void* user_data, uint32_t param_index, double value);
    void     (*set_param_end)(void* user_data, uint32_t param_index);
    /* Writes UTF-8 PresetCatalog JSON into out_buf (up to out_cap bytes); returns byte count written. */
    size_t   (*get_preset_catalog_json)(void* user_data, uint8_t* out_buf, size_t out_cap);
    /* Preset actions: "prev", "next", "load", "init", "save", "save_as", "rename", "delete",
     * "copy", "paste", "reveal", "rescan". `arg` carries preset id or new name when applicable. */
    void     (*preset_action)(void* user_data, const char* action, const char* arg);
    /* Fills header and optional spectrum/tap float buffers. Returns 1 if live data was written. */
    int32_t  (*get_analysis_snapshot)(
        void*                user_data,
        MudUiAnalysisHeader* out_header,
        float*               in_bins,
        float*               out_bins,
        float*               delta_bins,
        uint32_t             max_bins,
        float*               taps,
        uint32_t             max_taps
    );
    /* Request the host DAW window to resize to logical (width, height). Returns 1 if accepted. */
    int32_t  (*request_resize)(void* user_data, uint32_t width, uint32_t height);
} MudUiHostCallbacks;

/* C ABI entry points exported by pkg/mud_ui (pure Blood RGBA8 renderer). */
uint64_t mud_ui_create(
    const uint8_t*            editor_json,
    size_t                    editor_json_len,
    const uint8_t*            params_json,
    size_t                    params_json_len,
    const uint8_t*            plugin_title,
    size_t                    plugin_title_len,
    const MudUiHostCallbacks* host_callbacks
);

void mud_ui_destroy(uint64_t handle);

void mud_ui_get_size(uint64_t handle, uint32_t* out_width, uint32_t* out_height);
void mud_ui_set_size(uint64_t handle, uint32_t width, uint32_t height);
void mud_ui_set_scale(uint64_t handle, double scale);

int32_t mud_ui_mouse_event(uint64_t handle, const MudUiMouseEvent* ev);
int32_t mud_ui_key_event(uint64_t handle, const MudUiKeyEvent* ev);

/* Ticks host state (params, presets, analysis), renders into premultiplied RGBA8 `rgba_out`
 * (must be at least width * height * 4 bytes), and writes `dirty_rect_out`.
 * Returns 1 if pixels were updated, 0 if unchanged. */
int32_t mud_ui_tick_and_render(
    uint64_t        handle,
    uint8_t*        rgba_out,
    size_t          rgba_len,
    uint32_t        width,
    uint32_t        height,
    MudUiDirtyRect* dirty_rect_out
);

/* Supply a pre-rendered GPU shader frame (format = MUD_UI_PIXEL_FORMAT_RGBA8_PREMUL or BGRA8_PREMUL). */
void mud_ui_set_shader_frame(
    uint64_t       handle,
    uint32_t       shader_index,
    const uint8_t* pixels,
    size_t         pixels_len,
    uint32_t       width,
    uint32_t       height,
    int32_t        pixel_format
);

void mud_ui_notify_params_changed(uint64_t handle);
void mud_ui_notify_presets_changed(uint64_t handle);

/* Query parsed Shader nodes (e.g. for offscreen Metal WGSL rendering on macOS).
 * Writes shader source bytes into out_src (up to out_src_len) and returns full byte length. */
uint32_t mud_ui_shader_count(uint64_t handle);
uint64_t mud_ui_shader_info(
    uint64_t  handle,
    uint32_t  shader_index,
    uint32_t* out_width,
    uint32_t* out_height,
    uint32_t* out_fps,
    uint8_t*  out_src,
    size_t    out_src_len
);

/* Copy the 64 custom shader uniforms (u.custom[0..63]) updated by the plugin's UI controller `on_frame`.
 * `out_f32_64` must point to a buffer of at least 64 floats. Returns 1 on success, 0 on invalid handle. */
int32_t mud_ui_get_custom_uniforms(uint64_t handle, float* out_f32_64);

/* Supply real-time audio->UI custom telemetry floats (up to 32 channels) for `on_frame(ctx)`. */
void mud_ui_set_telemetry(uint64_t handle, const float* values, size_t count);

#ifdef __cplusplus
}
#endif

#endif /* MUD_UI_H */
