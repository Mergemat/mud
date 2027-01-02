// Concrete `CLAP_EXT_GUI` bridge connecting `host/clap` <-> `pkg/mud_ui` + `host/ui/`.
// Zero JUCE dependencies. Works across macOS (NSView + Metal WGSL shaders),
// Windows (HWND + pinned Blood DLL + dynamic Vulkan WGSL shaders), and
// Linux (X11 + CLAP timer + dynamic Vulkan WGSL shaders).

#if !defined(_WIN32) && !defined(__APPLE__)
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#ifndef _POSIX_C_SOURCE
#define _POSIX_C_SOURCE 200809L
#endif
#endif

#include "mud_gui_hooks.h"
#include "mud_platform_view.h"
#include "mud_ui.h"
#ifndef __APPLE__
#include "vulkan_shader.h"
#endif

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
    int rc = system(cmd);
    (void)rc;
#endif
}
#endif

// --- Optional `u.custom[64]` Uniforms Hook ---

static mud_gui_custom_uniforms_fn g_custom_uniforms_hook = NULL;
static void*                      g_custom_uniforms_user_data = NULL;

void mud_gui_set_custom_uniforms_hook(mud_gui_custom_uniforms_fn fn, void* user_data) {
    g_custom_uniforms_hook = fn;
    g_custom_uniforms_user_data = user_data;
}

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
    int32_t  (*get_custom_uniforms)(uint64_t, float*);
    void     (*set_telemetry)(uint64_t, const float*, size_t);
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
    BIND_UI(get_custom_uniforms, "mud_ui_get_custom_uniforms");
    BIND_UI(set_telemetry, "mud_ui_set_telemetry");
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
    out->get_custom_uniforms = mud_ui_get_custom_uniforms;
    out->set_telemetry = mud_ui_set_telemetry;
    return true;
#endif
}

// --- Parameter Normalization Metadata (`params.json` -> `u.params[0..1]`) ---

typedef struct MudParamNormMeta {
    double   min_val;
    double   max_val;
    bool     logarithmic;
    bool     is_bool;
    double*  choice_values;
    uint32_t choice_count;
} MudParamNormMeta;

static float normalize_param_value(const MudParamNormMeta* m, double plain) {
    if (!isfinite(plain)) plain = 0.0;
    if (!m) {
        if (plain < 0.0) return 0.0f;
        if (plain > 1.0) return 1.0f;
        return (float)plain;
    }
    if (m->choice_count > 0u && m->choice_values) {
        if (m->choice_count == 1u) return 0.0f;
        uint32_t best = 0u;
        double best_d = fabs(m->choice_values[0] - plain);
        for (uint32_t i = 1u; i < m->choice_count; ++i) {
            double d = fabs(m->choice_values[i] - plain);
            if (d < best_d) {
                best_d = d;
                best = i;
            }
        }
        return (float)((double)best / (double)(m->choice_count - 1u));
    }
    if (m->is_bool) {
        return plain >= 0.5 ? 1.0f : 0.0f;
    }
    if (m->max_val <= m->min_val) return 0.0f;
    double v = plain;
    if (v < m->min_val) v = m->min_val;
    if (v > m->max_val) v = m->max_val;
    double t;
    if (m->logarithmic && m->min_val > 0.0 && m->max_val > m->min_val) {
        t = log2(v / m->min_val) / log2(m->max_val / m->min_val);
    } else {
        t = (v - m->min_val) / (m->max_val - m->min_val);
    }
    if (t < 0.0) t = 0.0;
    if (t > 1.0) t = 1.0;
    return (float)t;
}

// --- Minimal Self-Contained JSON Reader (for `params.json` & `editor.json` shader nodes) ---

typedef struct JsonCursor {
    const char* p;
    const char* end;
} JsonCursor;

static void json_skip_ws(JsonCursor* c) {
    while (c->p < c->end) {
        char ch = *c->p;
        if (ch == ' ' || ch == '\t' || ch == '\r' || ch == '\n') c->p++;
        else break;
    }
}

static bool json_consume(JsonCursor* c, char ch) {
    json_skip_ws(c);
    if (c->p < c->end && *c->p == ch) {
        c->p++;
        return true;
    }
    return false;
}

static int hex_nibble(char ch) {
    if (ch >= '0' && ch <= '9') return ch - '0';
    if (ch >= 'a' && ch <= 'f') return ch - 'a' + 10;
    if (ch >= 'A' && ch <= 'F') return ch - 'A' + 10;
    return -1;
}

static bool json_parse_string(JsonCursor* c, char** out_str, size_t* out_len) {
    if (out_str) *out_str = NULL;
    if (out_len) *out_len = 0;
    json_skip_ws(c);
    if (c->p >= c->end || *c->p != '"') return false;
    c->p++;

    size_t cap = 64u;
    size_t len = 0u;
    char* buf = out_str ? (char*)malloc(cap) : NULL;
    if (out_str && !buf) return false;

    while (c->p < c->end) {
        char ch = *c->p++;
        if (ch == '"') {
            if (buf) buf[len] = '\0';
            if (out_str) *out_str = buf;
            if (out_len) *out_len = len;
            return true;
        }
        if (ch == '\\') {
            if (c->p >= c->end) { free(buf); return false; }
            char esc = *c->p++;
            char out_bytes[4];
            size_t out_n = 1u;
            switch (esc) {
                case '"':  out_bytes[0] = '"';  break;
                case '\\': out_bytes[0] = '\\'; break;
                case '/':  out_bytes[0] = '/';  break;
                case 'b':  out_bytes[0] = '\b'; break;
                case 'f':  out_bytes[0] = '\f'; break;
                case 'n':  out_bytes[0] = '\n'; break;
                case 'r':  out_bytes[0] = '\r'; break;
                case 't':  out_bytes[0] = '\t'; break;
                case 'u': {
                    if (c->p + 4 > c->end) { free(buf); return false; }
                    uint32_t cp = 0u;
                    for (int k = 0; k < 4; ++k) {
                        int d = hex_nibble(c->p[k]);
                        if (d < 0) { free(buf); return false; }
                        cp = (cp << 4) | (uint32_t)d;
                    }
                    c->p += 4;
                    if (cp < 0x80u) {
                        out_bytes[0] = (char)cp;
                        out_n = 1u;
                    } else if (cp < 0x800u) {
                        out_bytes[0] = (char)(0xC0u | (cp >> 6));
                        out_bytes[1] = (char)(0x80u | (cp & 0x3Fu));
                        out_n = 2u;
                    } else {
                        out_bytes[0] = (char)(0xE0u | (cp >> 12));
                        out_bytes[1] = (char)(0x80u | ((cp >> 6) & 0x3Fu));
                        out_bytes[2] = (char)(0x80u | (cp & 0x3Fu));
                        out_n = 3u;
                    }
                    break;
                }
                default:
                    out_bytes[0] = esc;
                    break;
            }
            if (buf) {
                if (len + out_n + 1u > cap) {
                    while (len + out_n + 1u > cap) cap *= 2u;
                    char* grown = (char*)realloc(buf, cap);
                    if (!grown) { free(buf); return false; }
                    buf = grown;
                }
                memcpy(buf + len, out_bytes, out_n);
            }
            len += out_n;
        } else {
            if (buf) {
                if (len + 2u > cap) {
                    cap *= 2u;
                    char* grown = (char*)realloc(buf, cap);
                    if (!grown) { free(buf); return false; }
                    buf = grown;
                }
                buf[len] = ch;
            }
            len += 1u;
        }
    }
    free(buf);
    return false;
}

static bool json_parse_number(JsonCursor* c, double* out_val) {
    json_skip_ws(c);
    if (c->p >= c->end) return false;
    char tmp[64];
    size_t n = 0u;
    const char* s = c->p;
    while (s < c->end && n < sizeof(tmp) - 1u) {
        char ch = *s;
        if ((ch >= '0' && ch <= '9') || ch == '-' || ch == '+' || ch == '.' || ch == 'e' || ch == 'E') {
            tmp[n++] = ch;
            s++;
        } else {
            break;
        }
    }
    if (n == 0u) return false;
    tmp[n] = '\0';
    char* ep = NULL;
    double v = strtod(tmp, &ep);
    if (ep == tmp) return false;
    c->p += (size_t)(ep - tmp);
    if (out_val) *out_val = v;
    return true;
}

static bool json_parse_bool(JsonCursor* c, bool* out_val) {
    json_skip_ws(c);
    if (c->p + 4 <= c->end && memcmp(c->p, "true", 4) == 0) {
        c->p += 4;
        if (out_val) *out_val = true;
        return true;
    }
    if (c->p + 5 <= c->end && memcmp(c->p, "false", 5) == 0) {
        c->p += 5;
        if (out_val) *out_val = false;
        return true;
    }
    return false;
}

static bool json_skip_value(JsonCursor* c, int depth) {
    if (depth > 64) return false;
    json_skip_ws(c);
    if (c->p >= c->end) return false;
    char ch = *c->p;
    if (ch == '"') {
        return json_parse_string(c, NULL, NULL);
    }
    if (ch == '{') {
        c->p++;
        if (json_consume(c, '}')) return true;
        for (;;) {
            if (!json_parse_string(c, NULL, NULL)) return false;
            if (!json_consume(c, ':')) return false;
            if (!json_skip_value(c, depth + 1)) return false;
            if (json_consume(c, ',')) continue;
            return json_consume(c, '}');
        }
    }
    if (ch == '[') {
        c->p++;
        if (json_consume(c, ']')) return true;
        for (;;) {
            if (!json_skip_value(c, depth + 1)) return false;
            if (json_consume(c, ',')) continue;
            return json_consume(c, ']');
        }
    }
    if (ch == 't' && c->p + 4 <= c->end && memcmp(c->p, "true", 4) == 0) { c->p += 4; return true; }
    if (ch == 'f' && c->p + 5 <= c->end && memcmp(c->p, "false", 5) == 0) { c->p += 5; return true; }
    if (ch == 'n' && c->p + 4 <= c->end && memcmp(c->p, "null", 4) == 0) { c->p += 4; return true; }
    return json_parse_number(c, NULL);
}

static void parse_params_norm_meta(
    const uint8_t*     params_json,
    size_t             params_len,
    MudParamNormMeta** out_meta,
    uint32_t*          out_count
) {
    *out_meta = NULL;
    *out_count = 0u;
    if (!params_json || params_len == 0u) return;

    JsonCursor c = { (const char*)params_json, (const char*)params_json + params_len };
    if (!json_consume(&c, '[')) return;
    if (json_consume(&c, ']')) return;

    MudParamNormMeta* arr = NULL;
    uint32_t count = 0u;
    uint32_t cap = 0u;

    for (;;) {
        if (!json_consume(&c, '{')) break;
        MudParamNormMeta m;
        memset(&m, 0, sizeof(m));
        m.min_val = 0.0;
        m.max_val = 1.0;

        if (!json_consume(&c, '}')) {
            for (;;) {
                char* key = NULL;
                if (!json_parse_string(&c, &key, NULL) || !json_consume(&c, ':')) {
                    free(key);
                    break;
                }
                if (strcmp(key, "min_val") == 0) {
                    json_parse_number(&c, &m.min_val);
                } else if (strcmp(key, "max_val") == 0) {
                    json_parse_number(&c, &m.max_val);
                } else if (strcmp(key, "logarithmic") == 0) {
                    json_parse_bool(&c, &m.logarithmic);
                } else if (strcmp(key, "unit") == 0) {
                    char* u = NULL;
                    if (json_parse_string(&c, &u, NULL) && u) {
                        if (strcmp(u, "Bool") == 0) m.is_bool = true;
                        free(u);
                    }
                } else if (strcmp(key, "choices") == 0) {
                    if (json_consume(&c, '[')) {
                        if (!json_consume(&c, ']')) {
                            uint32_t ccap = 0u;
                            for (;;) {
                                if (!json_consume(&c, '{')) break;
                                double cv = 0.0;
                                bool has_v = false;
                                if (!json_consume(&c, '}')) {
                                    for (;;) {
                                        char* ck = NULL;
                                        if (!json_parse_string(&c, &ck, NULL) || !json_consume(&c, ':')) {
                                            free(ck);
                                            break;
                                        }
                                        if (strcmp(ck, "value") == 0) {
                                            has_v = json_parse_number(&c, &cv);
                                        } else {
                                            json_skip_value(&c, 0);
                                        }
                                        free(ck);
                                        if (json_consume(&c, ',')) continue;
                                        json_consume(&c, '}');
                                        break;
                                    }
                                }
                                if (has_v) {
                                    if (m.choice_count == ccap) {
                                        uint32_t nc = ccap ? ccap * 2u : 8u;
                                        double* g = (double*)realloc(m.choice_values, nc * sizeof(double));
                                        if (g) { m.choice_values = g; ccap = nc; }
                                    }
                                    if (m.choice_count < ccap) {
                                        m.choice_values[m.choice_count++] = cv;
                                    }
                                }
                                if (json_consume(&c, ',')) continue;
                                json_consume(&c, ']');
                                break;
                            }
                        }
                    } else {
                        json_skip_value(&c, 0);
                    }
                } else {
                    json_skip_value(&c, 0);
                }
                free(key);
                if (json_consume(&c, ',')) continue;
                json_consume(&c, '}');
                break;
            }
        }

        if (count < MUD_SHADER_MAX_PARAMS) {
            if (count == cap) {
                uint32_t nc = cap ? cap * 2u : 32u;
                MudParamNormMeta* g = (MudParamNormMeta*)realloc(arr, nc * sizeof(MudParamNormMeta));
                if (!g) {
                    free(m.choice_values);
                    break;
                }
                arr = g;
                cap = nc;
            }
            arr[count++] = m;
        } else {
            free(m.choice_values);
        }

        if (json_consume(&c, ',')) continue;
        json_consume(&c, ']');
        break;
    }

    *out_meta = arr;
    *out_count = count;
}

static uint32_t* decode_spirv_hex(const char* hex, size_t hex_len, size_t* out_word_count) {
    *out_word_count = 0u;
    if (!hex || hex_len < 40u || (hex_len % 8u) != 0u) return NULL;
    const size_t wc = hex_len / 8u;
    uint32_t* words = (uint32_t*)malloc(wc * sizeof(uint32_t));
    if (!words) return NULL;
    for (size_t i = 0; i < wc; ++i) {
        uint32_t w = 0u;
        for (size_t k = 0; k < 8u; ++k) {
            int d = hex_nibble(hex[i * 8u + k]);
            if (d < 0) {
                free(words);
                return NULL;
            }
            w = (w << 4) | (uint32_t)d;
        }
        words[i] = w;
    }
    if (words[0] != 0x07230203u) {
        free(words);
        return NULL;
    }
    *out_word_count = wc;
    return words;
}

typedef struct ParsedShaderNode {
    uint32_t               width;
    uint32_t               height;
    uint32_t               fps;
    char*                  metal_source;
    size_t                 metal_source_len;
    uint32_t*              spirv_words;
    size_t                 spirv_word_count;
    MudShaderResourceDesc* resources;
    MudShaderUniformWord** res_values_owned;
    uint32_t               resource_count;
    MudShaderKernelDesc*   kernels;
    char**                 kernel_entry_owned;
    char**                 kernel_metal_owned;
    uint32_t**             kernel_shared_owned;
    uint32_t               kernel_count;
    uint32_t*              sizes;
    uint32_t               size_count;
} ParsedShaderNode;

static void free_parsed_shader_node(ParsedShaderNode* n) {
    if (!n) return;
    free(n->metal_source);
    free(n->spirv_words);
    if (n->res_values_owned) {
        for (uint32_t i = 0; i < n->resource_count; ++i) free(n->res_values_owned[i]);
        free(n->res_values_owned);
    }
    free(n->resources);
    if (n->kernel_entry_owned) {
        for (uint32_t i = 0; i < n->kernel_count; ++i) free(n->kernel_entry_owned[i]);
        free(n->kernel_entry_owned);
    }
    if (n->kernel_metal_owned) {
        for (uint32_t i = 0; i < n->kernel_count; ++i) free(n->kernel_metal_owned[i]);
        free(n->kernel_metal_owned);
    }
    if (n->kernel_shared_owned) {
        for (uint32_t i = 0; i < n->kernel_count; ++i) free(n->kernel_shared_owned[i]);
        free(n->kernel_shared_owned);
    }
    free(n->kernels);
    free(n->sizes);
    memset(n, 0, sizeof(*n));
}

static void parse_u32_array3(JsonCursor* c, uint32_t out[3]) {
    out[0] = 1u; out[1] = 1u; out[2] = 1u;
    if (!json_consume(c, '[')) { json_skip_value(c, 0); return; }
    if (json_consume(c, ']')) return;
    for (uint32_t i = 0; ; ++i) {
        double v = 1.0;
        if (json_parse_number(c, &v) && i < 3u) {
            out[i] = v >= 1.0 ? (uint32_t)llround(v) : 1u;
        }
        if (json_consume(c, ',')) continue;
        json_consume(c, ']');
        break;
    }
}

static void parse_u32_list(JsonCursor* c, uint32_t** out_arr, uint32_t* out_count) {
    *out_arr = NULL;
    *out_count = 0u;
    if (!json_consume(c, '[')) { json_skip_value(c, 0); return; }
    if (json_consume(c, ']')) return;
    uint32_t cap = 0u;
    for (;;) {
        double v = 0.0;
        if (json_parse_number(c, &v)) {
            if (*out_count == cap) {
                uint32_t nc = cap ? cap * 2u : 4u;
                uint32_t* g = (uint32_t*)realloc(*out_arr, nc * sizeof(uint32_t));
                if (g) { *out_arr = g; cap = nc; }
            }
            if (*out_count < cap) {
                (*out_arr)[(*out_count)++] = v > 0.0 ? (uint32_t)llround(v) : 0u;
            }
        } else {
            json_skip_value(c, 0);
        }
        if (json_consume(c, ',')) continue;
        json_consume(c, ']');
        break;
    }
}

static void parse_shader_gpu_object(JsonCursor* c, ParsedShaderNode* node) {
    if (!json_consume(c, '{')) { json_skip_value(c, 0); return; }
    if (json_consume(c, '}')) return;
    for (;;) {
        char* key = NULL;
        if (!json_parse_string(c, &key, NULL) || !json_consume(c, ':')) {
            free(key);
            break;
        }
        if (strcmp(key, "resources") == 0 && json_consume(c, '[')) {
            if (!json_consume(c, ']')) {
                uint32_t rcap = 0u;
                for (;;) {
                    if (!json_consume(c, '{')) { json_skip_value(c, 0); break; }
                    MudShaderResourceDesc r;
                    memset(&r, 0, sizeof(r));
                    bool supported = false;
                    MudShaderUniformWord* vals = NULL;
                    uint32_t vcnt = 0u;
                    if (!json_consume(c, '}')) {
                        for (;;) {
                            char* rk = NULL;
                            if (!json_parse_string(c, &rk, NULL) || !json_consume(c, ':')) {
                                free(rk);
                                break;
                            }
                            if (strcmp(rk, "kind") == 0) {
                                char* ks = NULL;
                                if (json_parse_string(c, &ks, NULL) && ks) {
                                    if (strcmp(ks, "Buffer") == 0) { r.kind = MUD_SHADER_RES_BUFFER; supported = true; }
                                    else if (strcmp(ks, "Uniform") == 0) { r.kind = MUD_SHADER_RES_UNIFORM; supported = true; }
                                    free(ks);
                                }
                            } else if (strcmp(rk, "slot") == 0) {
                                double v = 0.0; if (json_parse_number(c, &v)) r.metal_slot = (uint32_t)llround(v);
                            } else if (strcmp(rk, "binding") == 0) {
                                double v = 0.0; if (json_parse_number(c, &v)) r.vk_binding = (uint32_t)llround(v);
                            } else if (strcmp(rk, "group") == 0) {
                                double v = 0.0; if (json_parse_number(c, &v)) r.group = (uint32_t)llround(v);
                            } else if (strcmp(rk, "original") == 0) {
                                double v = 0.0; if (json_parse_number(c, &v)) r.original = (uint32_t)llround(v);
                            } else if (strcmp(rk, "stages") == 0) {
                                double v = 0.0; if (json_parse_number(c, &v)) r.stages = (uint32_t)llround(v);
                            } else if (strcmp(rk, "bytes") == 0) {
                                double v = 0.0; if (json_parse_number(c, &v)) r.bytes = (uint32_t)llround(v);
                            } else if (strcmp(rk, "values") == 0 && json_consume(c, '[')) {
                                if (!json_consume(c, ']')) {
                                    uint32_t vcap = 0u;
                                    for (;;) {
                                        if (!json_consume(c, '{')) { json_skip_value(c, 0); break; }
                                        MudShaderUniformWord w;
                                        memset(&w, 0, sizeof(w));
                                        if (!json_consume(c, '}')) {
                                            for (;;) {
                                                char* wk = NULL;
                                                if (!json_parse_string(c, &wk, NULL) || !json_consume(c, ':')) {
                                                    free(wk);
                                                    break;
                                                }
                                                double v = 0.0;
                                                if (strcmp(wk, "param") == 0 && json_parse_number(c, &v)) {
                                                    w.is_param = 1u;
                                                    w.param_index = (uint32_t)llround(v);
                                                } else if (strcmp(wk, "bits") == 0 && json_parse_number(c, &v)) {
                                                    w.is_param = 0u;
                                                    w.bits = (uint32_t)(uint64_t)llround(v);
                                                } else {
                                                    json_skip_value(c, 0);
                                                }
                                                free(wk);
                                                if (json_consume(c, ',')) continue;
                                                json_consume(c, '}');
                                                break;
                                            }
                                        }
                                        if (vcnt == vcap) {
                                            uint32_t nc = vcap ? vcap * 2u : 8u;
                                            MudShaderUniformWord* g = (MudShaderUniformWord*)realloc(vals, nc * sizeof(MudShaderUniformWord));
                                            if (g) { vals = g; vcap = nc; }
                                        }
                                        if (vcnt < vcap) vals[vcnt++] = w;
                                        if (json_consume(c, ',')) continue;
                                        json_consume(c, ']');
                                        break;
                                    }
                                }
                            } else {
                                json_skip_value(c, 0);
                            }
                            free(rk);
                            if (json_consume(c, ',')) continue;
                            json_consume(c, '}');
                            break;
                        }
                    }
                    if (supported) {
                        if (node->resource_count == rcap) {
                            uint32_t nc = rcap ? rcap * 2u : 4u;
                            MudShaderResourceDesc* gr = (MudShaderResourceDesc*)realloc(node->resources, nc * sizeof(MudShaderResourceDesc));
                            MudShaderUniformWord** gv = (MudShaderUniformWord**)realloc(node->res_values_owned, nc * sizeof(MudShaderUniformWord*));
                            if (gr && gv) {
                                node->resources = gr;
                                node->res_values_owned = gv;
                                rcap = nc;
                            } else {
                                if (gr) node->resources = gr;
                                if (gv) node->res_values_owned = gv;
                                free(vals);
                                vals = NULL;
                            }
                        }
                        if (node->resource_count < rcap) {
                            r.values = vals;
                            r.value_count = vcnt;
                            node->resources[node->resource_count] = r;
                            node->res_values_owned[node->resource_count] = vals;
                            node->resource_count += 1u;
                        }
                    } else {
                        free(vals);
                    }
                    if (json_consume(c, ',')) continue;
                    json_consume(c, ']');
                    break;
                }
            }
        } else if (strcmp(key, "kernels") == 0 && json_consume(c, '[')) {
            if (!json_consume(c, ']')) {
                uint32_t kcap = 0u;
                for (;;) {
                    if (!json_consume(c, '{')) { json_skip_value(c, 0); break; }
                    MudShaderKernelDesc k;
                    memset(&k, 0, sizeof(k));
                    k.threads[0] = k.threads[1] = k.threads[2] = 1u;
                    k.groups[0] = k.groups[1] = k.groups[2] = 1u;
                    char* entry = NULL;
                    char* metal = NULL;
                    uint32_t* shared = NULL;
                    uint32_t shared_n = 0u;
                    if (!json_consume(c, '}')) {
                        for (;;) {
                            char* kk = NULL;
                            if (!json_parse_string(c, &kk, NULL) || !json_consume(c, ':')) {
                                free(kk);
                                break;
                            }
                            if (strcmp(kk, "entry") == 0) {
                                free(entry);
                                json_parse_string(c, &entry, NULL);
                            } else if (strcmp(kk, "metal") == 0) {
                                free(metal);
                                json_parse_string(c, &metal, NULL);
                            } else if (strcmp(kk, "threads") == 0) {
                                parse_u32_array3(c, k.threads);
                            } else if (strcmp(kk, "groups") == 0) {
                                parse_u32_array3(c, k.groups);
                            } else if (strcmp(kk, "shared") == 0) {
                                free(shared);
                                parse_u32_list(c, &shared, &shared_n);
                            } else {
                                json_skip_value(c, 0);
                            }
                            free(kk);
                            if (json_consume(c, ',')) continue;
                            json_consume(c, '}');
                            break;
                        }
                    }
                    if (node->kernel_count == kcap) {
                        uint32_t nc = kcap ? kcap * 2u : 4u;
                        MudShaderKernelDesc* gk = (MudShaderKernelDesc*)realloc(node->kernels, nc * sizeof(MudShaderKernelDesc));
                        char** ge = (char**)realloc(node->kernel_entry_owned, nc * sizeof(char*));
                        char** gm = (char**)realloc(node->kernel_metal_owned, nc * sizeof(char*));
                        uint32_t** gs = (uint32_t**)realloc(node->kernel_shared_owned, nc * sizeof(uint32_t*));
                        if (gk && ge && gm && gs) {
                            node->kernels = gk;
                            node->kernel_entry_owned = ge;
                            node->kernel_metal_owned = gm;
                            node->kernel_shared_owned = gs;
                            kcap = nc;
                        } else {
                            if (gk) node->kernels = gk;
                            if (ge) node->kernel_entry_owned = ge;
                            if (gm) node->kernel_metal_owned = gm;
                            if (gs) node->kernel_shared_owned = gs;
                            free(entry); free(metal); free(shared);
                            entry = metal = NULL; shared = NULL;
                        }
                    }
                    if (node->kernel_count < kcap) {
                        k.entry_name = entry;
                        k.metal_name = metal ? metal : entry;
                        k.shared_bytes = shared;
                        k.shared_count = shared_n;
                        node->kernels[node->kernel_count] = k;
                        node->kernel_entry_owned[node->kernel_count] = entry;
                        node->kernel_metal_owned[node->kernel_count] = metal;
                        node->kernel_shared_owned[node->kernel_count] = shared;
                        node->kernel_count += 1u;
                    }
                    if (json_consume(c, ',')) continue;
                    json_consume(c, ']');
                    break;
                }
            }
        } else if (strcmp(key, "sizes") == 0) {
            free(node->sizes);
            parse_u32_list(c, &node->sizes, &node->size_count);
        } else {
            json_skip_value(c, 0);
        }
        free(key);
        if (json_consume(c, ',')) continue;
        json_consume(c, '}');
        break;
    }
}

static void parse_editor_shader_nodes(
    const uint8_t*     editor_json,
    size_t             editor_len,
    ParsedShaderNode** out_nodes,
    uint32_t*          out_count
) {
    *out_nodes = NULL;
    *out_count = 0u;
    if (!editor_json || editor_len == 0u) return;

    JsonCursor c = { (const char*)editor_json, (const char*)editor_json + editor_len };
    if (!json_consume(&c, '{')) return;
    if (json_consume(&c, '}')) return;

    ParsedShaderNode* list = NULL;
    uint32_t count = 0u;
    uint32_t cap = 0u;

    for (;;) {
        char* key = NULL;
        if (!json_parse_string(&c, &key, NULL) || !json_consume(&c, ':')) {
            free(key);
            break;
        }
        if (strcmp(key, "nodes") == 0 && json_consume(&c, '[')) {
            if (!json_consume(&c, ']')) {
                for (;;) {
                    if (!json_consume(&c, '{')) { json_skip_value(&c, 0); break; }
                    bool is_shader = false;
                    double w = 256.0, h = 128.0, sc = 1.0, fps = 30.0;
                    ParsedShaderNode cur;
                    memset(&cur, 0, sizeof(cur));
                    char* spirv_hex = NULL;
                    size_t spirv_hex_len = 0u;

                    if (!json_consume(&c, '}')) {
                        for (;;) {
                            char* nk = NULL;
                            if (!json_parse_string(&c, &nk, NULL) || !json_consume(&c, ':')) {
                                free(nk);
                                break;
                            }
                            if (strcmp(nk, "type") == 0) {
                                char* ts = NULL;
                                if (json_parse_string(&c, &ts, NULL) && ts) {
                                    if (strcmp(ts, "Shader") == 0) is_shader = true;
                                    free(ts);
                                }
                            } else if (strcmp(nk, "width") == 0) {
                                json_parse_number(&c, &w);
                            } else if (strcmp(nk, "height") == 0) {
                                json_parse_number(&c, &h);
                            } else if (strcmp(nk, "scale") == 0) {
                                json_parse_number(&c, &sc);
                            } else if (strcmp(nk, "fps") == 0) {
                                json_parse_number(&c, &fps);
                            } else if (strcmp(nk, "source") == 0) {
                                free(cur.metal_source);
                                json_parse_string(&c, &cur.metal_source, &cur.metal_source_len);
                            } else if (strcmp(nk, "spirv") == 0) {
                                free(spirv_hex);
                                json_parse_string(&c, &spirv_hex, &spirv_hex_len);
                            } else if (strcmp(nk, "gpu") == 0) {
                                parse_shader_gpu_object(&c, &cur);
                            } else {
                                json_skip_value(&c, 0);
                            }
                            free(nk);
                            if (json_consume(&c, ',')) continue;
                            json_consume(&c, '}');
                            break;
                        }
                    }

                    if (is_shader && count < 64u) {
                        double use_sc = sc > 0.0 ? sc : 1.0;
                        long long rw = llround(w * use_sc);
                        long long rh = llround(h * use_sc);
                        long long rfps = llround(fps);
                        cur.width = rw > 0 ? (uint32_t)rw : 1u;
                        cur.height = rh > 0 ? (uint32_t)rh : 1u;
                        cur.fps = rfps > 0 ? (uint32_t)rfps : 30u;
                        if (spirv_hex && spirv_hex_len > 0u) {
                            cur.spirv_words = decode_spirv_hex(spirv_hex, spirv_hex_len, &cur.spirv_word_count);
                        }
                        if (count == cap) {
                            uint32_t nc = cap ? cap * 2u : 4u;
                            ParsedShaderNode* g = (ParsedShaderNode*)realloc(list, nc * sizeof(ParsedShaderNode));
                            if (g) { list = g; cap = nc; }
                        }
                        if (count < cap) {
                            list[count++] = cur;
                        } else {
                            free_parsed_shader_node(&cur);
                        }
                    } else {
                        free_parsed_shader_node(&cur);
                    }
                    free(spirv_hex);

                    if (json_consume(&c, ',')) continue;
                    json_consume(&c, ']');
                    break;
                }
            }
        } else {
            json_skip_value(&c, 0);
        }
        free(key);
        if (json_consume(&c, ',')) continue;
        json_consume(&c, '}');
        break;
    }

    *out_nodes = list;
    *out_count = count;
}

// --- Cross-Platform Shader Slot & Bridge State ---

typedef struct MudBridgeShaderSlot {
#ifdef __APPLE__
    MudMacShader* shader;
#else
    MudVkShader*  shader;
#endif
    uint32_t      width;
    uint32_t      height;
    uint32_t      fps;
    double        last_render_sec;
} MudBridgeShaderSlot;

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
    double                last_tick_sec;
    MudParamNormMeta*     param_meta;
    uint32_t              param_meta_count;
    uint32_t              param_count;
    MudBridgeShaderSlot*  shaders;
    uint32_t              shader_count;
    MudShaderUniforms     shader_uniforms;
    bool                  had_telemetry;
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

// --- 3-OS WGSL Shader Tick (Metal on macOS, dynamically loaded Vulkan on Windows/Linux) ---

static void bridge_populate_custom_uniforms(const MudGuiBridge* b, float out_custom[MUD_SHADER_MAX_CUSTOM]) {
    memset(out_custom, 0, MUD_SHADER_MAX_CUSTOM * sizeof(float));
    if (g_custom_uniforms_hook) {
        (void)g_custom_uniforms_hook(b->ui_handle, out_custom, MUD_SHADER_MAX_CUSTOM, g_custom_uniforms_user_data);
    } else if (b && b->ui_api.get_custom_uniforms && b->ui_handle) {
        (void)b->ui_api.get_custom_uniforms(b->ui_handle, out_custom);
    }
}

static void bridge_on_before_tick(void* ctx) {
    MudGuiBridge* b = (MudGuiBridge*)ctx;
    if (!b || !b->ui_handle) return;

    // Push latest wait-free audio->UI custom telemetry (up to 32 floats) before `mud_ui_tick_and_render`.
    if (b->host && b->host->read_telemetry && b->ui_api.set_telemetry) {
        float telem_buf[32];
        const uint32_t telem_n = b->host->read_telemetry(b->host->host_ctx, telem_buf, 32u);
        if (telem_n > 0u) {
            b->ui_api.set_telemetry(b->ui_handle, telem_buf, (size_t)telem_n);
            b->had_telemetry = true;
        } else if (b->had_telemetry) {
            b->ui_api.set_telemetry(b->ui_handle, telem_buf, 0u);
            b->had_telemetry = false;
        }
    }

    if (!b->view || b->shader_count == 0u || !b->shaders) return;

    const double now = monotonic_seconds();
    b->last_tick_sec = now;

    // Check if any shader layer is due before assembling the full 25,912-byte MUD buffer.
    bool any_due = false;
    for (uint32_t si = 0; si < b->shader_count; ++si) {
        const MudBridgeShaderSlot* slot = &b->shaders[si];
        if (!slot->shader) continue;
        const double period = slot->fps > 0u ? (1.0 / (double)slot->fps) : (1.0 / 30.0);
        if (slot->last_render_sec <= 0.0 || (now - slot->last_render_sec) >= (period * 0.9)) {
            any_due = true;
            break;
        }
    }
    if (!any_due) return;

    // Assemble complete, untruncated `MUD` uniform buffer (25,912 bytes).
    MudShaderUniforms* u = &b->shader_uniforms;
    memset(u, 0, sizeof(*u));
    u->time = (float)(now - b->start_sec);
    u->rate = 48000.0f;

    const uint32_t np = b->param_count <= MUD_SHADER_MAX_PARAMS ? b->param_count : MUD_SHADER_MAX_PARAMS;
    u->param_count = np;
    for (uint32_t i = 0; i < np; ++i) {
        const double plain = bridge_get_param(b, i);
        const MudParamNormMeta* meta = (b->param_meta && i < b->param_meta_count) ? &b->param_meta[i] : NULL;
        u->params[i] = normalize_param_value(meta, plain);
    }

    // Populate live audio metrics & spectrum bins when audio is active.
    MudUiAnalysisHeader hdr;
    if (bridge_get_analysis_snapshot(
            b, &hdr,
            u->input, u->output, u->delta,
            MUD_SHADER_SPECTRUM_BINS,
            NULL, 0u)) {
        u->live = hdr.live ? 1u : 0u;
        if (hdr.sample_rate > 0.0) u->rate = (float)hdr.sample_rate;
        u->rms = hdr.out_rms;
        u->peak = hdr.out_peak;
        u->correlation = hdr.out_corr;
        u->mono_loss = hdr.out_mono_loss;
        u->peak_hz = hdr.out_peak_hz;
    }

    // Populate `u.custom[64]` via registered hook or Track B `mud_ui_get_custom_uniforms`.
    bridge_populate_custom_uniforms(b, u->custom);

    for (uint32_t si = 0; si < b->shader_count; ++si) {
        MudBridgeShaderSlot* slot = &b->shaders[si];
        if (!slot->shader) continue;
        const double period = slot->fps > 0u ? (1.0 / (double)slot->fps) : (1.0 / 30.0);
        if (slot->last_render_sec > 0.0 && (now - slot->last_render_sec) < (period * 0.9)) {
            continue;
        }
        slot->last_render_sec = now;
        const uint32_t sw = slot->width > 0u ? slot->width : 256u;
        const uint32_t sh = slot->height > 0u ? slot->height : 128u;
        u->resolution[0] = (float)sw;
        u->resolution[1] = (float)sh;
#ifdef __APPLE__
        mud_macos_shader_render(slot->shader, b->view, si, sw, sh, u);
#else
        mud_vk_shader_render_to_view(slot->shader, b->view, si, sw, sh, u);
#endif
    }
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
    if (b->shaders) {
        for (uint32_t i = 0; i < b->shader_count; ++i) {
            if (b->shaders[i].shader) {
#ifdef __APPLE__
                mud_macos_shader_destroy(b->shaders[i].shader);
#else
                mud_vk_shader_destroy(b->shaders[i].shader);
#endif
            }
        }
        free(b->shaders);
        b->shaders = NULL;
        b->shader_count = 0u;
    }
    if (b->param_meta) {
        for (uint32_t i = 0; i < b->param_meta_count; ++i) {
            free(b->param_meta[i].choice_values);
        }
        free(b->param_meta);
        b->param_meta = NULL;
        b->param_meta_count = 0u;
    }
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
    b->last_tick_sec = b->start_sec;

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

    // Parse parameter min/max/log/choice metadata for exact `0..1` normalization of `u.params[]`.
    parse_params_norm_meta(params_buf, params_len, &b->param_meta, &b->param_meta_count);
    b->param_count = b->param_meta_count;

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
        cb_destroy(b);
        return false;
    }

    uint32_t w = 720u, h = 416u;
    b->ui_api.get_size(b->ui_handle, &w, &h);
    if (w < 160u) w = 160u;
    if (h < 120u) h = 120u;
    b->width = w;
    b->height = h;
    if (b->param_count == 0u) {
        b->param_count = 128u;
    }

    // Initialize offscreen WGSL shader layers declared in `editor.json` across all 3 OSes:
    // - macOS: Metal (`@compute` + `@group(1)` persistent MTLBuffer + fragment pass)
    // - Windows/Linux: dynamically loaded Vulkan 1.1 (`@compute` + `@group(1)` persistent storage + fragment pass;
    //   gracefully disabled if no Vulkan ICD/driver is installed).
    ParsedShaderNode* parsed_shaders = NULL;
    uint32_t parsed_count = 0u;
    parse_editor_shader_nodes(editor_json, editor_json_len, &parsed_shaders, &parsed_count);
    if (parsed_count > 0u && parsed_shaders) {
        b->shaders = (MudBridgeShaderSlot*)calloc(parsed_count, sizeof(MudBridgeShaderSlot));
        if (b->shaders) {
            b->shader_count = parsed_count;
            for (uint32_t si = 0; si < parsed_count; ++si) {
                const ParsedShaderNode* pn = &parsed_shaders[si];
                MudShaderDesc desc;
                memset(&desc, 0, sizeof(desc));
                desc.metal_source = pn->metal_source;
                desc.metal_source_len = pn->metal_source_len;
                desc.spirv_words = pn->spirv_words;
                desc.spirv_word_count = pn->spirv_word_count;
                desc.resources = pn->resources;
                desc.resource_count = pn->resource_count;
                desc.kernels = pn->kernels;
                desc.kernel_count = pn->kernel_count;
                desc.sizes = pn->sizes;
                desc.size_count = pn->size_count;

                b->shaders[si].width = pn->width;
                b->shaders[si].height = pn->height;
                b->shaders[si].fps = pn->fps;
#ifdef __APPLE__
                b->shaders[si].shader = mud_macos_shader_create(&desc);
#else
                b->shaders[si].shader = mud_vk_shader_create(&desc);
#endif
            }
        }
        for (uint32_t si = 0; si < parsed_count; ++si) {
            free_parsed_shader_node(&parsed_shaders[si]);
        }
        free(parsed_shaders);
    }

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
