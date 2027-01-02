// Concrete `CLAP_EXT_GUI` bridge connecting `host/clap` <-> `pkg/mud_ui` + `host/ui/`.
// Zero JUCE dependencies. Works across macOS (NSView + Metal WGSL shaders),
// Windows (HWND + pinned Blood DLL), and Linux (X11 + CLAP timer).

#if !defined(_WIN32) && !defined(__APPLE__) && !defined(_POSIX_C_SOURCE)
#define _POSIX_C_SOURCE 200809L
#endif

#include "mud_gui_hooks.h"
#include "mud_platform_view.h"
#include "mud_ui.h"

#include <clap/ext/gui.h>

#include <math.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

#ifdef _WIN32
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <shellapi.h>
#endif

#ifdef __APPLE__
extern void   mud_os_clipboard_set_utf8(const char* utf8, size_t len);
extern size_t mud_os_clipboard_get_utf8(char* out_buf, size_t out_cap);
extern void   mud_os_reveal_directory(const char* path_utf8);
#else
static void mud_os_clipboard_set_utf8(const char* utf8, size_t len) {
#ifdef _WIN32
    if (!utf8 || len == 0) return;
    int wlen = MultiByteToWideChar(CP_UTF8, 0, utf8, (int)len, NULL, 0);
    if (wlen <= 0) return;
    if (!OpenClipboard(NULL)) return;
    EmptyClipboard();
    HGLOBAL hg = GlobalAlloc(GMEM_MOVEABLE, (size_t)(wlen + 1) * sizeof(wchar_t));
    if (hg) {
        wchar_t* dst = (wchar_t*)GlobalLock(hg);
        if (dst) {
            MultiByteToWideChar(CP_UTF8, 0, utf8, (int)len, dst, wlen);
            dst[wlen] = L'\0';
            GlobalUnlock(hg);
            SetClipboardData(CF_UNICODETEXT, hg);
        } else {
            GlobalFree(hg);
        }
    }
    CloseClipboard();
#else
    (void)utf8; (void)len;
#endif
}

static size_t mud_os_clipboard_get_utf8(char* out_buf, size_t out_cap) {
    if (!out_buf || out_cap == 0) return 0;
    out_buf[0] = '\0';
#ifdef _WIN32
    if (!OpenClipboard(NULL)) return 0;
    HANDLE h = GetClipboardData(CF_UNICODETEXT);
    size_t written = 0;
    if (h) {
        const wchar_t* src = (const wchar_t*)GlobalLock(h);
        if (src) {
            int n = WideCharToMultiByte(CP_UTF8, 0, src, -1, out_buf, (int)out_cap, NULL, NULL);
            if (n > 1) written = (size_t)(n - 1);
            GlobalUnlock(h);
        }
    }
    CloseClipboard();
    return written;
#else
    return 0;
#endif
}

static void mud_os_reveal_directory(const char* path_utf8) {
    if (!path_utf8 || !path_utf8[0]) return;
#ifdef _WIN32
    wchar_t wpath[MAX_PATH * 4];
    if (MultiByteToWideChar(CP_UTF8, 0, path_utf8, -1, wpath, (int)(sizeof(wpath) / sizeof(wpath[0]))) > 0) {
        ShellExecuteW(NULL, L"open", wpath, NULL, NULL, SW_SHOWNORMAL);
    }
#else
    char cmd[1024];
    snprintf(cmd, sizeof(cmd), "xdg-open '%s' >/dev/null 2>&1 &", path_utf8);
    (void)system(cmd);
#endif
}
#endif

// Resolved `pkg/mud_ui` function table (directly linked on POSIX, or resolved from
// the permanently pinned Blood DLL on Windows).
typedef struct MudUiFullApi {
    uint64_t (*create)(const uint8_t*, size_t, const uint8_t*, size_t, const uint8_t*, size_t, const MudUiHostCallbacks*);
    void     (*destroy)(uint64_t);
    void     (*get_size)(uint64_t, uint32_t*, uint32_t*);
    void     (*set_size)(uint64_t, uint32_t, uint32_t);
    void     (*set_scale)(uint64_t, double);
    int32_t  (*mouse_event)(uint64_t, const MudUiMouseEvent*);
    int32_t  (*key_event)(uint64_t, const MudUiKeyEvent*);
    int32_t  (*tick_and_render)(uint64_t, uint8_t*, size_t, uint32_t, uint32_t, MudUiDirtyRect*);
    void     (*set_shader_frame)(uint64_t, uint32_t, const uint8_t*, size_t, uint32_t, uint32_t, int32_t);
    void     (*notify_params_changed)(uint64_t);
    void     (*notify_presets_changed)(uint64_t);
    uint32_t (*shader_count)(uint64_t);
    uint64_t (*shader_info)(uint64_t, uint32_t, uint32_t*, uint32_t*, uint32_t*, uint8_t*, size_t);
} MudUiFullApi;

static bool resolve_ui_full_api(const mud_gui_host_t* host, MudUiFullApi* out) {
    memset(out, 0, sizeof(*out));
#ifdef MUD_KERNEL_DLL
    if (!host || !host->resolve_blood_symbol) return false;
    #define BIND_UI(field, sym) \
        do { \
            void* _p = host->resolve_blood_symbol(sym); \
            if (!_p) { \
                fprintf(stderr, "mud_gui: missing Blood UI export '%s'\n", sym); \
                return false; \
            } \
            memcpy(&out->field, &_p, sizeof(out->field)); \
        } while (0)
    BIND_UI(create, "mud_ui_create");
    BIND_UI(destroy, "mud_ui_destroy");
    BIND_UI(get_size, "mud_ui_get_size");
    BIND_UI(set_size, "mud_ui_set_size");
    BIND_UI(set_scale, "mud_ui_set_scale");
    BIND_UI(mouse_event, "mud_ui_mouse_event");
    BIND_UI(key_event, "mud_ui_key_event");
    BIND_UI(tick_and_render, "mud_ui_tick_and_render");
    BIND_UI(set_shader_frame, "mud_ui_set_shader_frame");
    BIND_UI(notify_params_changed, "mud_ui_notify_params_changed");
    BIND_UI(notify_presets_changed, "mud_ui_notify_presets_changed");
    BIND_UI(shader_count, "mud_ui_shader_count");
    BIND_UI(shader_info, "mud_ui_shader_info");
    #undef BIND_UI
    return true;
#else
    (void)host;
    out->create = mud_ui_create;
    out->destroy = mud_ui_destroy;
    out->get_size = mud_ui_get_size;
    out->set_size = mud_ui_set_size;
    out->set_scale = mud_ui_set_scale;
    out->mouse_event = mud_ui_mouse_event;
    out->key_event = mud_ui_key_event;
    out->tick_and_render = mud_ui_tick_and_render;
    out->set_shader_frame = mud_ui_set_shader_frame;
    out->notify_params_changed = mud_ui_notify_params_changed;
    out->notify_presets_changed = mud_ui_notify_presets_changed;
    out->shader_count = mud_ui_shader_count;
    out->shader_info = mud_ui_shader_info;
    return true;
#endif
}

#ifdef __APPLE__
typedef struct MudBridgeShaderSlot {
    MudMacShader* shader;
    uint32_t      width;
    uint32_t      height;
    uint32_t      fps;
    double        last_render_sec;
} MudBridgeShaderSlot;
#endif

typedef struct MudGuiBridge {
    const mud_gui_host_t* host;
    MudUiFullApi          ui_api;
    MudUiApi              view_api;
    uint64_t              ui_handle;
    MudPlatformView*      view;
    uint32_t              width;
    uint32_t              height;
    double                scale;
    double                start_sec;
    uint32_t              param_count;
#ifdef __APPLE__
    MudBridgeShaderSlot*  shaders;
    uint32_t              shader_count;
#endif
} MudGuiBridge;

static double monotonic_seconds(void) {
#ifdef _WIN32
    LARGE_INTEGER freq, now;
    QueryPerformanceFrequency(&freq);
    QueryPerformanceCounter(&now);
    return freq.QuadPart > 0 ? (double)now.QuadPart / (double)freq.QuadPart : 0.0;
#else
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (double)ts.tv_sec + (double)ts.tv_nsec * 1.0e-9;
#endif
}

// --- `MudUiHostCallbacks` implementations ---

static double bridge_get_param(void* user_data, uint32_t param_index) {
    MudGuiBridge* b = (MudGuiBridge*)user_data;
    if (!b || !b->host || !b->host->get_param_plain) return 0.0;
    return b->host->get_param_plain(b->host->host_ctx, param_index);
}

static void bridge_set_param_begin(void* user_data, uint32_t param_index) {
    MudGuiBridge* b = (MudGuiBridge*)user_data;
    if (b && b->host && b->host->set_param_begin) {
        b->host->set_param_begin(b->host->host_ctx, param_index);
    }
}

static void bridge_set_param_value(void* user_data, uint32_t param_index, double value) {
    MudGuiBridge* b = (MudGuiBridge*)user_data;
    if (b && b->host && b->host->set_param_value) {
        b->host->set_param_value(b->host->host_ctx, param_index, value);
    }
}

static void bridge_set_param_end(void* user_data, uint32_t param_index) {
    MudGuiBridge* b = (MudGuiBridge*)user_data;
    if (b && b->host && b->host->set_param_end) {
        b->host->set_param_end(b->host->host_ctx, param_index);
    }
}

static size_t bridge_get_preset_catalog_json(void* user_data, uint8_t* out_buf, size_t out_cap) {
    MudGuiBridge* b = (MudGuiBridge*)user_data;
    if (!b || !b->host || !b->host->get_preset_catalog_json) return 0;
    return b->host->get_preset_catalog_json(b->host->host_ctx, out_buf, out_cap);
}

static void bridge_preset_action(void* user_data, const char* action, const char* arg) {
    MudGuiBridge* b = (MudGuiBridge*)user_data;
    if (!b || !b->host || !b->host->preset_action || !action) return;

    char clip_in[32768];
    const char* use_arg = arg ? arg : "";
    if (strcmp(action, "paste") == 0 && use_arg[0] == '\0') {
        if (mud_os_clipboard_get_utf8(clip_in, sizeof(clip_in)) > 0) {
            use_arg = clip_in;
        }
    }

    uint8_t out_buf[32768];
    uint64_t out_len = 0;
    int32_t flags = b->host->preset_action(
        b->host->host_ctx, action, use_arg, out_buf, sizeof(out_buf) - 1, &out_len
    );
    if ((flags & 2) != 0 && out_len > 0) {
        size_t n = out_len < (sizeof(out_buf) - 1) ? (size_t)out_len : (sizeof(out_buf) - 1);
        out_buf[n] = '\0';
        if (strcmp(action, "copy") == 0) {
            mud_os_clipboard_set_utf8((const char*)out_buf, n);
        } else if (strcmp(action, "reveal") == 0) {
            mud_os_reveal_directory((const char*)out_buf);
        }
    }
}

// Compute a 65-bin Hann-windowed magnitude spectrum (dB) on the UI thread from the
// 128-sample mono-summed audio snapshot (zero audio-thread cost).
static void compute_ui_spectrum_65(
    const float* wave_l,
    const float* wave_r,
    uint32_t     wave_n,
    float*       out_bins,
    uint32_t     max_bins,
    float*       out_peak_hz,
    double       sample_rate
) {
    const uint32_t n = wave_n <= 128u ? wave_n : 128u;
    const uint32_t bins = max_bins >= 65u ? 65u : max_bins;
    if (n < 8u || bins == 0u || !out_bins) return;

    float x[128];
    const double two_pi = 6.28318530717958647692;
    const double inv_nm1 = n > 1u ? (1.0 / (double)(n - 1u)) : 1.0;
    for (uint32_t i = 0; i < n; ++i) {
        const double w = 0.5 * (1.0 - cos(two_pi * (double)i * inv_nm1));
        x[i] = (float)(0.5 * ((double)wave_l[i] + (double)wave_r[i]) * w);
    }

    const double inv_n = 2.0 / (double)n;
    double best_mag = 0.0;
    uint32_t best_k = 0;
    for (uint32_t k = 0; k < bins; ++k) {
        const double ang_step = two_pi * (double)k / (double)n;
        double re = 0.0;
        double im = 0.0;
        for (uint32_t i = 0; i < n; ++i) {
            const double ang = ang_step * (double)i;
            re += (double)x[i] * cos(ang);
            im -= (double)x[i] * sin(ang);
        }
        const double mag = sqrt(re * re + im * im) * inv_n;
        if (k > 0u && mag > best_mag) {
            best_mag = mag;
            best_k = k;
        }
        double db = mag > 1.0e-7 ? (20.0 * log10(mag)) : -144.0;
        if (db < -144.0) db = -144.0;
        if (db > 24.0) db = 24.0;
        out_bins[k] = (float)db;
    }
    if (out_peak_hz && best_mag > 1.0e-6 && sample_rate > 0.0) {
        *out_peak_hz = (float)((double)best_k * sample_rate / (double)n);
    }
}

static int32_t bridge_get_analysis_snapshot(
    void*                user_data,
    MudUiAnalysisHeader* out_header,
    float*               in_bins,
    float*               out_bins,
    float*               delta_bins,
    uint32_t             max_bins,
    float*               taps,
    uint32_t             max_taps
) {
    MudGuiBridge* b = (MudGuiBridge*)user_data;
    if (!b || !b->host || !b->host->get_analysis_snapshot || !out_header) return 0;

    MudClapAnalysisOut raw;
    memset(&raw, 0, sizeof(raw));
    if (!b->host->get_analysis_snapshot(b->host->host_ctx, &raw) || !raw.live) {
        return 0;
    }

    memset(out_header, 0, sizeof(*out_header));
    out_header->live = raw.live;
    out_header->has_in_corr = raw.has_in_corr;
    out_header->in_mono_null = raw.in_mono_null;
    out_header->has_out_corr = raw.has_out_corr;
    out_header->out_mono_null = raw.out_mono_null;
    out_header->sample_rate = raw.sample_rate;
    out_header->in_rms = raw.in_rms;
    out_header->in_rms_l = raw.in_rms_l;
    out_header->in_rms_r = raw.in_rms_r;
    out_header->in_peak = raw.in_peak;
    out_header->in_peak_l = raw.in_peak_l;
    out_header->in_peak_r = raw.in_peak_r;
    out_header->in_corr = raw.in_corr;
    out_header->in_mono_loss = raw.in_mono_loss;
    out_header->in_peak_hz = raw.in_peak_hz;
    out_header->out_rms = raw.out_rms;
    out_header->out_rms_l = raw.out_rms_l;
    out_header->out_rms_r = raw.out_rms_r;
    out_header->out_peak = raw.out_peak;
    out_header->out_peak_l = raw.out_peak_l;
    out_header->out_peak_r = raw.out_peak_r;
    out_header->out_corr = raw.out_corr;
    out_header->out_mono_loss = raw.out_mono_loss;
    out_header->out_peak_hz = raw.out_peak_hz;

    uint32_t nt = raw.tap_count < max_taps ? raw.tap_count : max_taps;
    if (nt > 64u) nt = 64u;
    out_header->tap_count = nt;
    if (taps && nt > 0u) {
        memcpy(taps, raw.taps, (size_t)nt * sizeof(float));
    }

    if (out_bins && max_bins >= 65u && raw.wave_count >= 8u) {
        float peak_hz = 0.0f;
        compute_ui_spectrum_65(raw.wave_l, raw.wave_r, raw.wave_count, out_bins, max_bins, &peak_hz, raw.sample_rate);
        out_header->out_peak_hz = peak_hz;
        out_header->bin_count = 65u;
        if (in_bins) {
            memcpy(in_bins, out_bins, 65u * sizeof(float));
        }
        if (delta_bins) {
            memset(delta_bins, 0, 65u * sizeof(float));
        }
    }
    return 1;
}

static int32_t bridge_request_resize(void* user_data, uint32_t width, uint32_t height) {
    MudGuiBridge* b = (MudGuiBridge*)user_data;
    if (!b || !b->host || !b->host->request_resize) return 0;
    return b->host->request_resize(b->host->host_ctx, width, height);
}

// --- macOS Metal WGSL Shader Tick ---

static void bridge_on_before_tick(void* ctx) {
#ifdef __APPLE__
    MudGuiBridge* b = (MudGuiBridge*)ctx;
    if (!b || !b->view || b->shader_count == 0u || !b->shaders) return;
    const double now = monotonic_seconds();
    const float elapsed = (float)(now - b->start_sec);

    float pvals[128];
    const uint32_t np = b->param_count <= 128u ? b->param_count : 128u;
    for (uint32_t i = 0; i < np; ++i) {
        pvals[i] = (float)bridge_get_param(b, i);
    }

    for (uint32_t si = 0; si < b->shader_count; ++si) {
        MudBridgeShaderSlot* slot = &b->shaders[si];
        if (!slot->shader) continue;
        const double period = slot->fps > 0u ? (1.0 / (double)slot->fps) : (1.0 / 30.0);
        if (slot->last_render_sec > 0.0 && (now - slot->last_render_sec) < (period * 0.9)) {
            continue;
        }
        slot->last_render_sec = now;
        mud_macos_shader_render(
            slot->shader, b->view, si,
            slot->width > 0u ? slot->width : 256u,
            slot->height > 0u ? slot->height : 128u,
            elapsed, pvals, np
        );
    }
#else
    (void)ctx;
#endif
}

// --- `mud_gui_callbacks_t` implementations ---

static bool cb_is_api_supported(void* user_data, const char* api, bool is_floating) {
    (void)user_data;
    if (is_floating || !api) return false;
#if defined(__APPLE__)
    return strcmp(api, CLAP_WINDOW_API_COCOA) == 0;
#elif defined(_WIN32)
    return strcmp(api, CLAP_WINDOW_API_WIN32) == 0;
#else
    return strcmp(api, CLAP_WINDOW_API_X11) == 0;
#endif
}

static bool cb_get_size(void* user_data, uint32_t* width, uint32_t* height) {
    MudGuiBridge* b = (MudGuiBridge*)user_data;
    if (!b) return false;
    uint32_t w = b->width;
    uint32_t h = b->height;
    if (b->ui_handle && b->ui_api.get_size) {
        b->ui_api.get_size(b->ui_handle, &w, &h);
    }
    if (width) *width = w;
    if (height) *height = h;
    return w > 0u && h > 0u;
}

static bool cb_can_resize(void* user_data) {
    (void)user_data;
    return true;
}

static bool cb_set_size(void* user_data, uint32_t width, uint32_t height) {
    MudGuiBridge* b = (MudGuiBridge*)user_data;
    if (!b || width == 0u || height == 0u) return false;
    b->width = width;
    b->height = height;
    if (b->view) {
        mud_platform_view_set_size(b->view, width, height);
    } else if (b->ui_handle && b->ui_api.set_size) {
        b->ui_api.set_size(b->ui_handle, width, height);
    }
    return true;
}

static bool cb_set_scale(void* user_data, double scale) {
    MudGuiBridge* b = (MudGuiBridge*)user_data;
    if (!b || scale <= 0.0) return false;
    b->scale = scale;
#if defined(__APPLE__)
    // On macOS Cocoa, NSView uses logical points and backingScaleFactor drives Retina DPI.
    // Accept the call cleanly without overriding a live Retina window's backingScaleFactor.
    return true;
#else
    if (b->view) {
        mud_platform_view_set_scale(b->view, scale);
    } else if (b->ui_handle && b->ui_api.set_scale) {
        b->ui_api.set_scale(b->ui_handle, scale);
    }
    return true;
#endif
}

static bool cb_set_parent(void* user_data, const char* api, void* native_handle) {
    MudGuiBridge* b = (MudGuiBridge*)user_data;
    if (!b || !native_handle || !cb_is_api_supported(user_data, api, false)) return false;

    if (!b->view) {
        MudPlatformViewConfig cfg;
        memset(&cfg, 0, sizeof(cfg));
        cfg.plugin_id = (b->host && b->host->plugin_id) ? b->host->plugin_id : "mud.plugin";
        cfg.ui_handle = b->ui_handle;
        cfg.initial_width = b->width;
        cfg.initial_height = b->height;
        cfg.initial_scale = b->scale > 0.0 ? b->scale : 1.0;
        cfg.target_fps = 60u;
        cfg.api = &b->view_api;
        cfg.on_before_tick = bridge_on_before_tick;
        cfg.tick_ctx = b;
        b->view = mud_platform_view_create(&cfg);
        if (!b->view) return false;
    }
    return mud_platform_view_attach(b->view, native_handle) != 0;
}

static bool cb_show(void* user_data) {
    MudGuiBridge* b = (MudGuiBridge*)user_data;
    if (!b) return false;
    if (b->view) mud_platform_view_show(b->view);
    return true;
}

static bool cb_hide(void* user_data) {
    MudGuiBridge* b = (MudGuiBridge*)user_data;
    if (!b) return false;
    if (b->view) mud_platform_view_hide(b->view);
    return true;
}

static void cb_on_timer(void* user_data) {
    MudGuiBridge* b = (MudGuiBridge*)user_data;
    if (b && b->view) {
        mud_platform_view_tick(b->view);
    }
}

static void cb_notify_params_changed(void* user_data) {
    MudGuiBridge* b = (MudGuiBridge*)user_data;
    if (b && b->ui_handle && b->ui_api.notify_params_changed) {
        b->ui_api.notify_params_changed(b->ui_handle);
    }
}

static void cb_notify_presets_changed(void* user_data) {
    MudGuiBridge* b = (MudGuiBridge*)user_data;
    if (b && b->ui_handle && b->ui_api.notify_presets_changed) {
        b->ui_api.notify_presets_changed(b->ui_handle);
    }
}

static void cb_destroy(void* user_data) {
    MudGuiBridge* b = (MudGuiBridge*)user_data;
    if (!b) return;
    if (b->view) {
        mud_platform_view_destroy(b->view);
        b->view = NULL;
    }
#ifdef __APPLE__
    if (b->shaders) {
        for (uint32_t i = 0; i < b->shader_count; ++i) {
            if (b->shaders[i].shader) {
                mud_macos_shader_destroy(b->shaders[i].shader);
            }
        }
        free(b->shaders);
        b->shaders = NULL;
        b->shader_count = 0;
    }
#endif
    if (b->ui_handle && b->ui_api.destroy) {
        b->ui_api.destroy(b->ui_handle);
        b->ui_handle = 0;
    }
    free(b);
}

// --- Factory Entry Point ---

static bool mud_gui_bridge_create(
    uint64_t              plugin_handle,
    const mud_gui_host_t* gui_host,
    const uint8_t*        editor_json,
    size_t                editor_json_len,
    mud_gui_callbacks_t*  out_callbacks
) {
    (void)plugin_handle;
    if (!gui_host || !out_callbacks) return false;

    MudGuiBridge* b = (MudGuiBridge*)calloc(1, sizeof(MudGuiBridge));
    if (!b) return false;
    b->host = gui_host;
    b->scale = 1.0;
    b->start_sec = monotonic_seconds();

    if (!resolve_ui_full_api(gui_host, &b->ui_api)) {
        free(b);
        return false;
    }
    b->view_api.get_size = b->ui_api.get_size;
    b->view_api.set_size = b->ui_api.set_size;
    b->view_api.set_scale = b->ui_api.set_scale;
    b->view_api.mouse_event = b->ui_api.mouse_event;
    b->view_api.key_event = b->ui_api.key_event;
    b->view_api.tick_and_render = b->ui_api.tick_and_render;
    b->view_api.set_shader_frame = b->ui_api.set_shader_frame;

    // Fetch `PluginSpec.params` JSON from the Blood plugin runtime.
    uint8_t* params_buf = NULL;
    size_t params_len = 0;
    if (gui_host->get_params_json) {
        uint64_t need = gui_host->get_params_json(gui_host->host_ctx, NULL, 0);
        if (need > 0 && need < (4u * 1024u * 1024u)) {
            params_buf = (uint8_t*)malloc((size_t)need + 1u);
            if (params_buf) {
                gui_host->get_params_json(gui_host->host_ctx, params_buf, (size_t)need);
                params_buf[need] = 0;
                params_len = (size_t)need;
            }
        }
    }

    MudUiHostCallbacks cbs;
    memset(&cbs, 0, sizeof(cbs));
    cbs.user_data = b;
    cbs.get_param = bridge_get_param;
    cbs.set_param_begin = bridge_set_param_begin;
    cbs.set_param_value = bridge_set_param_value;
    cbs.set_param_end = bridge_set_param_end;
    cbs.get_preset_catalog_json = bridge_get_preset_catalog_json;
    cbs.preset_action = bridge_preset_action;
    cbs.get_analysis_snapshot = bridge_get_analysis_snapshot;
    cbs.request_resize = bridge_request_resize;

    const char* title = gui_host->plugin_name ? gui_host->plugin_name : "MUD Plugin";
    b->ui_handle = b->ui_api.create(
        editor_json, editor_json_len,
        params_buf, params_len,
        (const uint8_t*)title, strlen(title),
        &cbs
    );
    free(params_buf);

    if (!b->ui_handle) {
        free(b);
        return false;
    }

    uint32_t w = 720u, h = 416u;
    b->ui_api.get_size(b->ui_handle, &w, &h);
    if (w < 160u) w = 160u;
    if (h < 120u) h = 120u;
    b->width = w;
    b->height = h;
    b->param_count = 128u;

#ifdef __APPLE__
    // Initialize any offscreen Metal WGSL shaders declared in `editor.json`.
    if (b->ui_api.shader_count && b->ui_api.shader_info) {
        uint32_t sc = b->ui_api.shader_count(b->ui_handle);
        if (sc > 0u && sc <= 64u) {
            b->shaders = (MudBridgeShaderSlot*)calloc(sc, sizeof(MudBridgeShaderSlot));
            if (b->shaders) {
                b->shader_count = sc;
                for (uint32_t si = 0; si < sc; ++si) {
                    uint32_t sw = 0, sh = 0, sfps = 30;
                    uint64_t slen = b->ui_api.shader_info(b->ui_handle, si, &sw, &sh, &sfps, NULL, 0);
                    if (slen > 0 && slen < (2u * 1024u * 1024u)) {
                        uint8_t* src = (uint8_t*)malloc((size_t)slen + 1u);
                        if (src) {
                            b->ui_api.shader_info(b->ui_handle, si, &sw, &sh, &sfps, src, (size_t)slen);
                            src[slen] = 0;
                            b->shaders[si].shader = mud_macos_shader_create((const char*)src, (size_t)slen);
                            b->shaders[si].width = sw;
                            b->shaders[si].height = sh;
                            b->shaders[si].fps = sfps;
                            free(src);
                        }
                    }
                }
            }
        }
    }
#endif

    memset(out_callbacks, 0, sizeof(*out_callbacks));
    out_callbacks->attached = 1u;
    out_callbacks->default_width = w;
    out_callbacks->default_height = h;
    out_callbacks->resizable = 1u;
    out_callbacks->user_data = b;
    out_callbacks->is_api_supported = cb_is_api_supported;
    out_callbacks->get_size = cb_get_size;
    out_callbacks->can_resize = cb_can_resize;
    out_callbacks->set_size = cb_set_size;
    out_callbacks->set_scale = cb_set_scale;
    out_callbacks->set_parent = cb_set_parent;
    out_callbacks->show = cb_show;
    out_callbacks->hide = cb_hide;
    out_callbacks->destroy = cb_destroy;
    out_callbacks->on_timer = cb_on_timer;
    out_callbacks->notify_params_changed = cb_notify_params_changed;
    out_callbacks->notify_presets_changed = cb_notify_presets_changed;
    return true;
}

void mud_gui_bridge_register(void) {
    mud_gui_set_factory(mud_gui_bridge_create);
}
