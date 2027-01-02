// Thin C11 CLAP v1.2 entry shim bridging MIT `clap` + `clap-wrapper` to the
// pure-Blood `pkg/mud_plugin` runtime. Zero JUCE dependencies.

#include "mud_clap_abi.h"
#include "mud_gui_hooks.h"

#include <clap/clap.h>
#include <clap/ext/preset-load.h>
#include <clap/factory/preset-discovery.h>

#include <stdbool.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

#ifdef _WIN32
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#endif

// Embedded generated assets from `embed_data.cmake`.
extern const uint8_t mud_embedded_presets_json[];
extern const size_t  mud_embedded_presets_json_len;
extern const uint8_t mud_embedded_editor_json[];
extern const size_t  mud_embedded_editor_json_len;

const uint8_t* mud_embedded_editor_data(size_t* out_len) {
    if (out_len) *out_len = mud_embedded_editor_json_len;
    return mud_embedded_editor_json;
}

const uint8_t* mud_embedded_presets_data(size_t* out_len) {
    if (out_len) *out_len = mud_embedded_presets_json_len;
    return mud_embedded_presets_json;
}

// --- Windows Blood cdylib loader with permanent DLL pinning ---
// Blood cdylib DLLs register process-level runtime/TLS state on Windows.
// Pinning the module with GET_MODULE_HANDLE_EX_FLAG_PIN ensures DAWs calling
// FreeLibrary() never unload the Blood runtime mid-process.

typedef struct MudClapVtable {
    uint64_t (*create)(const uint8_t*, size_t);
    void     (*destroy)(uint64_t);
    uint32_t (*init)(uint64_t);
    uint32_t (*activate)(uint64_t, double, uint32_t, uint32_t);
    void     (*deactivate)(uint64_t);
    uint32_t (*start_processing)(uint64_t);
    void     (*stop_processing)(uint64_t);
    void     (*reset)(uint64_t);
    int32_t  (*process)(
        uint64_t,
        float*, size_t, float*, size_t,
        const float*, size_t, const float*, size_t,
        const MudClapTransport*,
        const MudClapEvent*, size_t,
        MudClapEvent*, size_t, uint32_t*
    );
    uint32_t (*audio_ports_count)(uint64_t, uint32_t);
    uint32_t (*audio_ports_get)(uint64_t, uint32_t, uint32_t, MudClapAudioPortInfo*);
    uint32_t (*note_ports_count)(uint64_t, uint32_t);
    uint32_t (*note_ports_get)(uint64_t, uint32_t, uint32_t, MudClapNotePortInfo*);
    uint32_t (*params_count)(uint64_t);
    uint32_t (*params_get_info)(uint64_t, uint32_t, MudClapParamInfo*);
    uint32_t (*params_get_value)(uint64_t, uint32_t, double*);
    uint32_t (*params_value_to_text)(uint64_t, uint32_t, double, uint8_t*, size_t);
    uint32_t (*params_text_to_value)(uint64_t, uint32_t, const uint8_t*, size_t, double*);
    void     (*params_flush)(uint64_t, const MudClapEvent*, size_t);
    uint32_t (*latency_get)(uint64_t);
    uint32_t (*take_latency_changed)(uint64_t);
    uint32_t (*tail_get)(uint64_t);
    uint64_t (*state_save)(uint64_t, uint8_t*, size_t);
    uint32_t (*state_load)(uint64_t, const uint8_t*, size_t);
    uint32_t (*preset_load)(uint64_t, uint32_t, const uint8_t*, size_t, const uint8_t*, size_t);
    uint64_t (*presets_discovery_json)(uint64_t, uint8_t*, size_t);
} MudClapVtable;

static MudClapVtable g_rt = {0};
static bool g_rt_loaded = false;
static mud_gui_factory_fn g_gui_factory = NULL;

void mud_gui_set_factory(mud_gui_factory_fn factory) {
    g_gui_factory = factory;
}

static bool load_blood_runtime(void) {
    if (g_rt_loaded) return true;
#ifdef MUD_KERNEL_DLL
#ifdef _WIN32
    HMODULE self_mod = NULL;
    if (!GetModuleHandleExW(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
            (LPCWSTR)&load_blood_runtime,
            &self_mod)) {
        return false;
    }
    wchar_t path[MAX_PATH * 4];
    DWORD len = GetModuleFileNameW(self_mod, path, (DWORD)(sizeof(path) / sizeof(path[0])));
    if (len == 0 || len >= (DWORD)(sizeof(path) / sizeof(path[0]))) return false;
    wchar_t* slash = wcsrchr(path, L'\\');
    if (!slash) slash = wcsrchr(path, L'/');
    if (!slash) return false;
    slash[1] = L'\0';

    wchar_t dll_w[MAX_PATH];
    int n = MultiByteToWideChar(CP_UTF8, 0, MUD_KERNEL_DLL, -1, dll_w, MAX_PATH);
    if (n <= 0) return false;
    if (wcslen(path) + wcslen(dll_w) + 1 >= (sizeof(path) / sizeof(path[0]))) return false;
    wcscat(path, dll_w);

    HMODULE mod = LoadLibraryW(path);
    if (!mod) return false;

    // Permanently pin the Blood DLL so DAW FreeLibrary calls never unload TLS state.
    HMODULE pinned = NULL;
    GetModuleHandleExW(
        GET_MODULE_HANDLE_EX_FLAG_PIN | GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS,
        (LPCWSTR)GetProcAddress(mod, "mud_clap_create"),
        &pinned
    );

    #define BIND_RT(field, sym) \
        do { \
            g_rt.field = (typeof(g_rt.field))(void*)GetProcAddress(mod, sym); \
            if (!g_rt.field) return false; \
        } while (0)
    BIND_RT(create, "mud_clap_create");
    BIND_RT(destroy, "mud_clap_destroy");
    BIND_RT(init, "mud_clap_init");
    BIND_RT(activate, "mud_clap_activate");
    BIND_RT(deactivate, "mud_clap_deactivate");
    BIND_RT(start_processing, "mud_clap_start_processing");
    BIND_RT(stop_processing, "mud_clap_stop_processing");
    BIND_RT(reset, "mud_clap_reset");
    BIND_RT(process, "mud_clap_process");
    BIND_RT(audio_ports_count, "mud_clap_audio_ports_count");
    BIND_RT(audio_ports_get, "mud_clap_audio_ports_get");
    BIND_RT(note_ports_count, "mud_clap_note_ports_count");
    BIND_RT(note_ports_get, "mud_clap_note_ports_get");
    BIND_RT(params_count, "mud_clap_params_count");
    BIND_RT(params_get_info, "mud_clap_params_get_info");
    BIND_RT(params_get_value, "mud_clap_params_get_value");
    BIND_RT(params_value_to_text, "mud_clap_params_value_to_text");
    BIND_RT(params_text_to_value, "mud_clap_params_text_to_value");
    BIND_RT(params_flush, "mud_clap_params_flush");
    BIND_RT(latency_get, "mud_clap_latency_get");
    BIND_RT(take_latency_changed, "mud_clap_take_latency_changed");
    BIND_RT(tail_get, "mud_clap_tail_get");
    BIND_RT(state_save, "mud_clap_state_save");
    BIND_RT(state_load, "mud_clap_state_load");
    BIND_RT(preset_load, "mud_clap_preset_load");
    BIND_RT(presets_discovery_json, "mud_clap_presets_discovery_json");
    #undef BIND_RT
    g_rt_loaded = true;
    return true;
#else
    return false;
#endif
#else
    g_rt.create = mud_clap_create;
    g_rt.destroy = mud_clap_destroy;
    g_rt.init = mud_clap_init;
    g_rt.activate = mud_clap_activate;
    g_rt.deactivate = mud_clap_deactivate;
    g_rt.start_processing = mud_clap_start_processing;
    g_rt.stop_processing = mud_clap_stop_processing;
    g_rt.reset = mud_clap_reset;
    g_rt.process = mud_clap_process;
    g_rt.audio_ports_count = mud_clap_audio_ports_count;
    g_rt.audio_ports_get = mud_clap_audio_ports_get;
    g_rt.note_ports_count = mud_clap_note_ports_count;
    g_rt.note_ports_get = mud_clap_note_ports_get;
    g_rt.params_count = mud_clap_params_count;
    g_rt.params_get_info = mud_clap_params_get_info;
    g_rt.params_get_value = mud_clap_params_get_value;
    g_rt.params_value_to_text = mud_clap_params_value_to_text;
    g_rt.params_text_to_value = mud_clap_params_text_to_value;
    g_rt.params_flush = mud_clap_params_flush;
    g_rt.latency_get = mud_clap_latency_get;
    g_rt.take_latency_changed = mud_clap_take_latency_changed;
    g_rt.tail_get = mud_clap_tail_get;
    g_rt.state_save = mud_clap_state_save;
    g_rt.state_load = mud_clap_state_load;
    g_rt.preset_load = mud_clap_preset_load;
    g_rt.presets_discovery_json = mud_clap_presets_discovery_json;
    g_rt_loaded = true;
    return true;
#endif
}

// --- Plugin Descriptor (populated from CMake compile definitions) ---

#ifndef MUD_PLUGIN_ID
#define MUD_PLUGIN_ID "audio.mud.fx.Mud0"
#endif
#ifndef MUD_PLUGIN_NAME
#define MUD_PLUGIN_NAME "MUDPlugin"
#endif
#ifndef MUD_PLUGIN_VENDOR
#define MUD_PLUGIN_VENDOR "MUD"
#endif
#ifndef MUD_PLUGIN_VERSION
#define MUD_PLUGIN_VERSION "0.1.0"
#endif

static const char* const g_plugin_features[] = {
#if defined(MUD_IS_INSTRUMENT) && MUD_IS_INSTRUMENT
    CLAP_PLUGIN_FEATURE_INSTRUMENT,
    CLAP_PLUGIN_FEATURE_SYNTHESIZER,
#else
    CLAP_PLUGIN_FEATURE_AUDIO_EFFECT,
#endif
    CLAP_PLUGIN_FEATURE_STEREO,
    NULL
};

static const clap_plugin_descriptor_t g_descriptor = {
    .clap_version = CLAP_VERSION_INIT,
    .id = MUD_PLUGIN_ID,
    .name = MUD_PLUGIN_NAME,
    .vendor = MUD_PLUGIN_VENDOR,
    .url = "https://mud.audio",
    .manual_url = "",
    .support_url = "",
    .version = MUD_PLUGIN_VERSION,
    .description = MUD_PLUGIN_NAME " (MUD)",
    .features = g_plugin_features,
};

// --- Per-Instance Wrapper ---

#define MUD_MAX_CLAP_EVENTS 2048

typedef struct MudClapInstance {
    clap_plugin_t plugin;
    const clap_host_t* host;
    const clap_host_latency_t* host_latency;
    const clap_host_params_t* host_params;
    uint64_t handle;
    bool is_offline;

    // Pre-allocated RT event staging arrays (zero allocations in process())
    MudClapEvent in_events[MUD_MAX_CLAP_EVENTS];
    MudClapEvent out_events[MUD_MAX_CLAP_EVENTS];

    // Pre-allocated scratch buffers if host passes separate in/out pointers
    float* scratch_l;
    float* scratch_r;
    size_t scratch_cap;

    // Pluggable Track 2 GUI callbacks
    mud_gui_callbacks_t gui;
} MudClapInstance;

static size_t collect_clap_events(const clap_input_events_t* in, MudClapEvent* dst, size_t cap) {
    if (!in || !in->size || !in->get) return 0;
    const uint32_t total = in->size(in);
    size_t count = 0;
    for (uint32_t i = 0; i < total && count < cap; ++i) {
        const clap_event_header_t* hdr = in->get(in, i);
        if (!hdr || hdr->space_id != CLAP_CORE_EVENT_SPACE_ID) continue;
        MudClapEvent ev;
        memset(&ev, 0, sizeof(ev));
        ev.time = hdr->time;
        ev.flags = hdr->flags;
        ev.key = -1;
        switch (hdr->type) {
            case CLAP_EVENT_PARAM_VALUE: {
                const clap_event_param_value_t* e = (const clap_event_param_value_t*)hdr;
                ev.kind = MUD_CLAP_EVENT_PARAM_VALUE;
                ev.param_id = e->param_id;
                ev.value = e->value;
                ev.key = e->key;
                ev.channel = e->channel;
                ev.port_index = e->port_index;
                dst[count++] = ev;
                break;
            }
            case CLAP_EVENT_PARAM_MOD: {
                const clap_event_param_mod_t* e = (const clap_event_param_mod_t*)hdr;
                ev.kind = MUD_CLAP_EVENT_PARAM_MOD;
                ev.param_id = e->param_id;
                ev.value = e->amount;
                ev.key = e->key;
                ev.channel = e->channel;
                ev.port_index = e->port_index;
                dst[count++] = ev;
                break;
            }
            case CLAP_EVENT_NOTE_ON: {
                const clap_event_note_t* e = (const clap_event_note_t*)hdr;
                ev.kind = MUD_CLAP_EVENT_NOTE_ON;
                ev.key = e->key;
                ev.channel = e->channel;
                ev.port_index = e->port_index;
                ev.value = e->velocity;
                dst[count++] = ev;
                break;
            }
            case CLAP_EVENT_NOTE_OFF: {
                const clap_event_note_t* e = (const clap_event_note_t*)hdr;
                ev.kind = MUD_CLAP_EVENT_NOTE_OFF;
                ev.key = e->key;
                ev.channel = e->channel;
                ev.port_index = e->port_index;
                ev.value = e->velocity;
                dst[count++] = ev;
                break;
            }
            case CLAP_EVENT_NOTE_CHOKE: {
                const clap_event_note_t* e = (const clap_event_note_t*)hdr;
                ev.kind = MUD_CLAP_EVENT_NOTE_CHOKE;
                ev.key = e->key;
                ev.channel = e->channel;
                ev.port_index = e->port_index;
                dst[count++] = ev;
                break;
            }
            case CLAP_EVENT_MIDI: {
                const clap_event_midi_t* e = (const clap_event_midi_t*)hdr;
                ev.kind = MUD_CLAP_EVENT_MIDI;
                ev.port_index = (int16_t)e->port_index;
                ev.midi_data[0] = e->data[0];
                ev.midi_data[1] = e->data[1];
                ev.midi_data[2] = e->data[2];
                dst[count++] = ev;
                break;
            }
            default:
                break;
        }
    }
    // Insertion-sort by sample offset (O(N) when already sorted; prevents host ordering bugs).
    for (size_t i = 1; i < count; ++i) {
        MudClapEvent key = dst[i];
        size_t j = i;
        while (j > 0 && dst[j - 1].time > key.time) {
            dst[j] = dst[j - 1];
            --j;
        }
        dst[j] = key;
    }
    return count;
}

// --- Audio Ports Extension ---

static uint32_t ext_audio_ports_count(const clap_plugin_t* plugin, bool is_input) {
    MudClapInstance* self = (MudClapInstance*)plugin->plugin_data;
    return g_rt.audio_ports_count(self->handle, is_input ? 1u : 0u);
}

static bool ext_audio_ports_get(
    const clap_plugin_t* plugin,
    uint32_t index,
    bool is_input,
    clap_audio_port_info_t* info
) {
    MudClapInstance* self = (MudClapInstance*)plugin->plugin_data;
    MudClapAudioPortInfo raw;
    memset(&raw, 0, sizeof(raw));
    if (!g_rt.audio_ports_get(self->handle, index, is_input ? 1u : 0u, &raw)) return false;
    memset(info, 0, sizeof(*info));
    info->id = raw.id;
    strncpy(info->name, raw.name, CLAP_NAME_SIZE - 1);
    info->flags = raw.flags;
    info->channel_count = raw.channel_count;
    info->port_type = (raw.port_type == MUD_CLAP_PORT_TYPE_MONO) ? CLAP_PORT_MONO : CLAP_PORT_STEREO;
    info->in_place_pair = raw.in_place_pair;
    return true;
}

static const clap_plugin_audio_ports_t g_ext_audio_ports = {
    .count = ext_audio_ports_count,
    .get = ext_audio_ports_get,
};

// --- Note Ports Extension ---

static uint32_t ext_note_ports_count(const clap_plugin_t* plugin, bool is_input) {
    MudClapInstance* self = (MudClapInstance*)plugin->plugin_data;
    return g_rt.note_ports_count(self->handle, is_input ? 1u : 0u);
}

static bool ext_note_ports_get(
    const clap_plugin_t* plugin,
    uint32_t index,
    bool is_input,
    clap_note_port_info_t* info
) {
    MudClapInstance* self = (MudClapInstance*)plugin->plugin_data;
    MudClapNotePortInfo raw;
    memset(&raw, 0, sizeof(raw));
    if (!g_rt.note_ports_get(self->handle, index, is_input ? 1u : 0u, &raw)) return false;
    memset(info, 0, sizeof(*info));
    info->id = raw.id;
    info->supported_dialects = raw.supported_dialects;
    info->preferred_dialect = raw.preferred_dialect;
    strncpy(info->name, raw.name, CLAP_NAME_SIZE - 1);
    return true;
}

static const clap_plugin_note_ports_t g_ext_note_ports = {
    .count = ext_note_ports_count,
    .get = ext_note_ports_get,
};

// --- Params Extension ---

static uint32_t ext_params_count(const clap_plugin_t* plugin) {
    MudClapInstance* self = (MudClapInstance*)plugin->plugin_data;
    return g_rt.params_count(self->handle);
}

static bool ext_params_get_info(
    const clap_plugin_t* plugin,
    uint32_t param_index,
    clap_param_info_t* info
) {
    MudClapInstance* self = (MudClapInstance*)plugin->plugin_data;
    MudClapParamInfo raw;
    memset(&raw, 0, sizeof(raw));
    if (!g_rt.params_get_info(self->handle, param_index, &raw)) return false;
    memset(info, 0, sizeof(*info));
    info->id = raw.id;
    info->flags = raw.flags;
    info->cookie = NULL;
    strncpy(info->name, raw.name, CLAP_NAME_SIZE - 1);
    strncpy(info->module, raw.module, CLAP_PATH_SIZE - 1);
    info->min_value = raw.min_value;
    info->max_value = raw.max_value;
    info->default_value = raw.default_value;
    return true;
}

static bool ext_params_get_value(const clap_plugin_t* plugin, clap_id param_id, double* out_value) {
    if (!out_value) return false;
    MudClapInstance* self = (MudClapInstance*)plugin->plugin_data;
    double val = 0.0;
    if (!g_rt.params_get_value(self->handle, param_id, &val)) return false;
    *out_value = val;
    return true;
}

static bool ext_params_value_to_text(
    const clap_plugin_t* plugin,
    clap_id param_id,
    double value,
    char* out_buffer,
    uint32_t out_buffer_capacity
) {
    if (!out_buffer || out_buffer_capacity == 0) return false;
    MudClapInstance* self = (MudClapInstance*)plugin->plugin_data;
    return g_rt.params_value_to_text(
        self->handle, param_id, value, (uint8_t*)out_buffer, (size_t)out_buffer_capacity
    ) != 0;
}

static bool ext_params_text_to_value(
    const clap_plugin_t* plugin,
    clap_id param_id,
    const char* param_value_text,
    double* out_value
) {
    if (!param_value_text || !out_value) return false;
    MudClapInstance* self = (MudClapInstance*)plugin->plugin_data;
    double val = 0.0;
    if (!g_rt.params_text_to_value(
            self->handle, param_id, (const uint8_t*)param_value_text, strlen(param_value_text), &val)) {
        return false;
    }
    *out_value = val;
    return true;
}

static void ext_params_flush(
    const clap_plugin_t* plugin,
    const clap_input_events_t* in,
    const clap_output_events_t* out
) {
    (void)out;
    MudClapInstance* self = (MudClapInstance*)plugin->plugin_data;
    const size_t n = collect_clap_events(in, self->in_events, MUD_MAX_CLAP_EVENTS);
    g_rt.params_flush(self->handle, n > 0 ? self->in_events : NULL, n);
}

static const clap_plugin_params_t g_ext_params = {
    .count = ext_params_count,
    .get_info = ext_params_get_info,
    .get_value = ext_params_get_value,
    .value_to_text = ext_params_value_to_text,
    .text_to_value = ext_params_text_to_value,
    .flush = ext_params_flush,
};

// --- Latency, Tail, Render Extensions ---

static uint32_t ext_latency_get(const clap_plugin_t* plugin) {
    MudClapInstance* self = (MudClapInstance*)plugin->plugin_data;
    return g_rt.latency_get(self->handle);
}

static const clap_plugin_latency_t g_ext_latency = {
    .get = ext_latency_get,
};

static uint32_t ext_tail_get(const clap_plugin_t* plugin) {
    MudClapInstance* self = (MudClapInstance*)plugin->plugin_data;
    return g_rt.tail_get(self->handle);
}

static const clap_plugin_tail_t g_ext_tail = {
    .get = ext_tail_get,
};

static bool ext_render_has_hard_realtime_requirement(const clap_plugin_t* plugin) {
    (void)plugin;
    return false;
}

static bool ext_render_set(const clap_plugin_t* plugin, clap_plugin_render_mode mode) {
    MudClapInstance* self = (MudClapInstance*)plugin->plugin_data;
    self->is_offline = (mode == CLAP_RENDER_OFFLINE);
    return true;
}

static const clap_plugin_render_t g_ext_render = {
    .has_hard_realtime_requirement = ext_render_has_hard_realtime_requirement,
    .set = ext_render_set,
};

// --- State Extension (UTF-8 JSON `mud.state` v1) ---

static bool ext_state_save(const clap_plugin_t* plugin, const clap_ostream_t* stream) {
    if (!stream || !stream->write) return false;
    MudClapInstance* self = (MudClapInstance*)plugin->plugin_data;
    const uint64_t needed = g_rt.state_save(self->handle, NULL, 0);
    if (needed == 0 || needed > (16u * 1024u * 1024u)) return false;
    uint8_t* buf = (uint8_t*)malloc((size_t)needed);
    if (!buf) return false;
    g_rt.state_save(self->handle, buf, (size_t)needed);
    size_t written = 0;
    bool ok = true;
    while (written < (size_t)needed) {
        int64_t n = stream->write(stream, buf + written, (uint64_t)(needed - written));
        if (n <= 0) { ok = false; break; }
        written += (size_t)n;
    }
    free(buf);
    return ok;
}

static bool ext_state_load(const clap_plugin_t* plugin, const clap_istream_t* stream) {
    if (!stream || !stream->read) return false;
    MudClapInstance* self = (MudClapInstance*)plugin->plugin_data;
    size_t cap = 4096;
    size_t len = 0;
    uint8_t* buf = (uint8_t*)malloc(cap);
    if (!buf) return false;
    for (;;) {
        if (len == cap) {
            if (cap >= (16u * 1024u * 1024u)) { free(buf); return false; }
            cap *= 2;
            uint8_t* next = (uint8_t*)realloc(buf, cap);
            if (!next) { free(buf); return false; }
            buf = next;
        }
        int64_t n = stream->read(stream, buf + len, (uint64_t)(cap - len));
        if (n < 0) { free(buf); return false; }
        if (n == 0) break;
        len += (size_t)n;
    }
    const bool ok = g_rt.state_load(self->handle, len > 0 ? buf : NULL, len) != 0;
    free(buf);
    if (ok && self->host_params && self->host_params->rescan) {
        self->host_params->rescan(self->host, CLAP_PARAM_RESCAN_VALUES);
    }
    return ok;
}

static const clap_plugin_state_t g_ext_state = {
    .save = ext_state_save,
    .load = ext_state_load,
};

// --- Preset Load Extension ---

static bool ext_preset_load_from_location(
    const clap_plugin_t* plugin,
    uint32_t location_kind,
    const char* location,
    const char* load_key
) {
    MudClapInstance* self = (MudClapInstance*)plugin->plugin_data;
    const uint8_t* loc_ptr = location ? (const uint8_t*)location : NULL;
    const size_t loc_len = location ? strlen(location) : 0;
    const uint8_t* key_ptr = load_key ? (const uint8_t*)load_key : NULL;
    const size_t key_len = load_key ? strlen(load_key) : 0;
    const bool ok = g_rt.preset_load(self->handle, location_kind, loc_ptr, loc_len, key_ptr, key_len) != 0;
    if (ok && self->host_params && self->host_params->rescan) {
        self->host_params->rescan(self->host, CLAP_PARAM_RESCAN_VALUES);
    }
    return ok;
}

static const clap_plugin_preset_load_t g_ext_preset_load = {
    .from_location = ext_preset_load_from_location,
};

// --- GUI Hook Extension (wired when Track 2 registers a GUI factory; NULL when headless) ---

static bool ext_gui_is_api_supported(const clap_plugin_t* plugin, const char* api, bool is_floating) {
    MudClapInstance* self = (MudClapInstance*)plugin->plugin_data;
    if (!self->gui.attached || !self->gui.is_api_supported) return false;
    return self->gui.is_api_supported(self->gui.user_data, api, is_floating);
}

static bool ext_gui_get_preferred_api(const clap_plugin_t* plugin, const char** api, bool* is_floating) {
    MudClapInstance* self = (MudClapInstance*)plugin->plugin_data;
    if (!self->gui.attached) return false;
    if (is_floating) *is_floating = false;
#if defined(__APPLE__)
    if (api) *api = CLAP_WINDOW_API_COCOA;
#elif defined(_WIN32)
    if (api) *api = CLAP_WINDOW_API_WIN32;
#else
    if (api) *api = CLAP_WINDOW_API_X11;
#endif
    return true;
}

static bool ext_gui_create(const clap_plugin_t* plugin, const char* api, bool is_floating) {
    MudClapInstance* self = (MudClapInstance*)plugin->plugin_data;
    if (!self->gui.attached) {
        if (!g_gui_factory) return false;
        if (!g_gui_factory(self->handle, mud_embedded_editor_json, mud_embedded_editor_json_len, &self->gui)) {
            return false;
        }
    }
    return ext_gui_is_api_supported(plugin, api, is_floating);
}

static void ext_gui_destroy(const clap_plugin_t* plugin) {
    MudClapInstance* self = (MudClapInstance*)plugin->plugin_data;
    if (self->gui.attached && self->gui.destroy) {
        self->gui.destroy(self->gui.user_data);
    }
    memset(&self->gui, 0, sizeof(self->gui));
}

static bool ext_gui_set_scale(const clap_plugin_t* plugin, double scale) {
    MudClapInstance* self = (MudClapInstance*)plugin->plugin_data;
    if (!self->gui.attached || !self->gui.set_scale) return false;
    return self->gui.set_scale(self->gui.user_data, scale);
}

static bool ext_gui_get_size(const clap_plugin_t* plugin, uint32_t* width, uint32_t* height) {
    MudClapInstance* self = (MudClapInstance*)plugin->plugin_data;
    if (!self->gui.attached) return false;
    if (self->gui.get_size) return self->gui.get_size(self->gui.user_data, width, height);
    if (width) *width = self->gui.default_width;
    if (height) *height = self->gui.default_height;
    return true;
}

static bool ext_gui_can_resize(const clap_plugin_t* plugin) {
    MudClapInstance* self = (MudClapInstance*)plugin->plugin_data;
    if (!self->gui.attached) return false;
    if (self->gui.can_resize) return self->gui.can_resize(self->gui.user_data);
    return self->gui.resizable != 0;
}

static bool ext_gui_get_resize_hints(const clap_plugin_t* plugin, clap_gui_resize_hints_t* hints) {
    (void)plugin;
    if (!hints) return false;
    hints->can_resize_horizontally = true;
    hints->can_resize_vertically = true;
    hints->preserve_aspect_ratio = false;
    hints->aspect_ratio_width = 0;
    hints->aspect_ratio_height = 0;
    return true;
}

static bool ext_gui_adjust_size(const clap_plugin_t* plugin, uint32_t* width, uint32_t* height) {
    (void)plugin;
    if (width && *width < 160) *width = 160;
    if (height && *height < 120) *height = 120;
    return true;
}

static bool ext_gui_set_size(const clap_plugin_t* plugin, uint32_t width, uint32_t height) {
    MudClapInstance* self = (MudClapInstance*)plugin->plugin_data;
    if (!self->gui.attached || !self->gui.set_size) return false;
    return self->gui.set_size(self->gui.user_data, width, height);
}

static bool ext_gui_set_parent(const clap_plugin_t* plugin, const clap_window_t* window) {
    MudClapInstance* self = (MudClapInstance*)plugin->plugin_data;
    if (!window || !self->gui.attached || !self->gui.set_parent) return false;
    return self->gui.set_parent(self->gui.user_data, window->api, window->ptr);
}

static bool ext_gui_set_transient(const clap_plugin_t* plugin, const clap_window_t* window) {
    (void)plugin;
    (void)window;
    return false;
}

static void ext_gui_suggest_title(const clap_plugin_t* plugin, const char* title) {
    (void)plugin;
    (void)title;
}

static bool ext_gui_show(const clap_plugin_t* plugin) {
    MudClapInstance* self = (MudClapInstance*)plugin->plugin_data;
    if (!self->gui.attached || !self->gui.show) return false;
    return self->gui.show(self->gui.user_data);
}

static bool ext_gui_hide(const clap_plugin_t* plugin) {
    MudClapInstance* self = (MudClapInstance*)plugin->plugin_data;
    if (!self->gui.attached || !self->gui.hide) return false;
    return self->gui.hide(self->gui.user_data);
}

static const clap_plugin_gui_t g_ext_gui = {
    .is_api_supported = ext_gui_is_api_supported,
    .get_preferred_api = ext_gui_get_preferred_api,
    .create = ext_gui_create,
    .destroy = ext_gui_destroy,
    .set_scale = ext_gui_set_scale,
    .get_size = ext_gui_get_size,
    .can_resize = ext_gui_can_resize,
    .get_resize_hints = ext_gui_get_resize_hints,
    .adjust_size = ext_gui_adjust_size,
    .set_size = ext_gui_set_size,
    .set_parent = ext_gui_set_parent,
    .set_transient = ext_gui_set_transient,
    .suggest_title = ext_gui_suggest_title,
    .show = ext_gui_show,
    .hide = ext_gui_hide,
};

// --- Core CLAP Plugin Lifecycle ---

static bool plugin_init(const clap_plugin_t* plugin) {
    MudClapInstance* self = (MudClapInstance*)plugin->plugin_data;
    if (self->host && self->host->get_extension) {
        self->host_latency = (const clap_host_latency_t*)self->host->get_extension(self->host, CLAP_EXT_LATENCY);
        self->host_params = (const clap_host_params_t*)self->host->get_extension(self->host, CLAP_EXT_PARAMS);
    }
    return g_rt.init(self->handle) != 0;
}

static void plugin_destroy(const clap_plugin_t* plugin) {
    MudClapInstance* self = (MudClapInstance*)plugin->plugin_data;
    if (self->gui.attached && self->gui.destroy) {
        self->gui.destroy(self->gui.user_data);
    }
    if (self->handle) {
        g_rt.destroy(self->handle);
        self->handle = 0;
    }
    free(self->scratch_l);
    free(self->scratch_r);
    free(self);
}

static bool plugin_activate(
    const clap_plugin_t* plugin,
    double sample_rate,
    uint32_t min_frames_count,
    uint32_t max_frames_count
) {
    MudClapInstance* self = (MudClapInstance*)plugin->plugin_data;
    const size_t cap = max_frames_count > 64 ? (size_t)max_frames_count : 64u;
    if (cap > self->scratch_cap) {
        float* nl = (float*)realloc(self->scratch_l, cap * sizeof(float));
        float* nr = (float*)realloc(self->scratch_r, cap * sizeof(float));
        if (!nl || !nr) {
            if (nl) self->scratch_l = nl;
            if (nr) self->scratch_r = nr;
            return false;
        }
        self->scratch_l = nl;
        self->scratch_r = nr;
        self->scratch_cap = cap;
    }
    return g_rt.activate(self->handle, sample_rate, min_frames_count, max_frames_count) != 0;
}

static void plugin_deactivate(const clap_plugin_t* plugin) {
    MudClapInstance* self = (MudClapInstance*)plugin->plugin_data;
    g_rt.deactivate(self->handle);
}

static bool plugin_start_processing(const clap_plugin_t* plugin) {
    MudClapInstance* self = (MudClapInstance*)plugin->plugin_data;
    return g_rt.start_processing(self->handle) != 0;
}

static void plugin_stop_processing(const clap_plugin_t* plugin) {
    MudClapInstance* self = (MudClapInstance*)plugin->plugin_data;
    g_rt.stop_processing(self->handle);
}

static void plugin_reset(const clap_plugin_t* plugin) {
    MudClapInstance* self = (MudClapInstance*)plugin->plugin_data;
    g_rt.reset(self->handle);
}

static clap_process_status plugin_process(const clap_plugin_t* plugin, const clap_process_t* process) {
    MudClapInstance* self = (MudClapInstance*)plugin->plugin_data;
    if (!process) return CLAP_PROCESS_ERROR;

    const uint32_t frames = process->frames_count;
    const size_t in_ev_n = collect_clap_events(process->in_events, self->in_events, MUD_MAX_CLAP_EVENTS);

    if (frames == 0) {
        if (in_ev_n > 0) g_rt.params_flush(self->handle, self->in_events, in_ev_n);
        return CLAP_PROCESS_CONTINUE;
    }

    if (process->audio_outputs_count == 0 || !process->audio_outputs || !process->audio_outputs[0].data32) {
        if (in_ev_n > 0) g_rt.params_flush(self->handle, self->in_events, in_ev_n);
        return CLAP_PROCESS_CONTINUE;
    }

    const clap_audio_buffer_t* out_bus = &process->audio_outputs[0];
    const uint32_t out_ch = out_bus->channel_count;
    if (out_ch == 0 || !out_bus->data32[0]) return CLAP_PROCESS_CONTINUE;

    float* out_l = out_bus->data32[0];
    float* out_r = (out_ch > 1 && out_bus->data32[1] && out_bus->data32[1] != out_l)
        ? out_bus->data32[1] : NULL;

    // Copy non-in-place input into output buffers (zero allocations).
    if (process->audio_inputs_count > 0 && process->audio_inputs && process->audio_inputs[0].data32) {
        const clap_audio_buffer_t* in_bus = &process->audio_inputs[0];
        if (in_bus->channel_count > 0 && in_bus->data32[0] && in_bus->data32[0] != out_l) {
            memcpy(out_l, in_bus->data32[0], (size_t)frames * sizeof(float));
        }
        if (out_r) {
            if (in_bus->channel_count > 1 && in_bus->data32[1]) {
                if (in_bus->data32[1] != out_r) {
                    memcpy(out_r, in_bus->data32[1], (size_t)frames * sizeof(float));
                }
            } else if (in_bus->channel_count > 0 && in_bus->data32[0]) {
                memcpy(out_r, in_bus->data32[0], (size_t)frames * sizeof(float));
            }
        }
    }

    // Optional sidechain bus (audio_inputs[1] for effects, or audio_inputs[0] for instruments).
    const float* side_l = NULL;
    const float* side_r = NULL;
    size_t side_l_len = 0;
    size_t side_r_len = 0;
    const uint32_t sc_idx =
#if defined(MUD_IS_INSTRUMENT) && MUD_IS_INSTRUMENT
        0u;
#else
        1u;
#endif
    if (process->audio_inputs_count > sc_idx && process->audio_inputs && process->audio_inputs[sc_idx].data32) {
        const clap_audio_buffer_t* sc = &process->audio_inputs[sc_idx];
        if (sc->channel_count > 0 && sc->data32[0]) {
            side_l = sc->data32[0];
            side_l_len = (size_t)frames;
            if (sc->channel_count > 1 && sc->data32[1]) {
                side_r = sc->data32[1];
                side_r_len = (size_t)frames;
            } else {
                side_r = side_l;
                side_r_len = (size_t)frames;
            }
        }
    }

    MudClapTransport tr;
    memset(&tr, 0, sizeof(tr));
    tr.is_offline = self->is_offline ? 1u : 0u;
    tr.tempo = 120.0;
    if (process->transport) {
        tr.playing = (process->transport->flags & CLAP_TRANSPORT_IS_PLAYING) ? 1u : 0u;
        if (process->transport->flags & CLAP_TRANSPORT_HAS_TEMPO) {
            tr.valid = 1u;
            tr.tempo = process->transport->tempo;
        }
        if (process->transport->flags & CLAP_TRANSPORT_HAS_BEATS_TIMELINE) {
            tr.song_pos_beats = (double)process->transport->song_pos_beats / (double)CLAP_BEATTIME_FACTOR;
        }
    }

    uint32_t out_ev_count = 0;
    const int32_t status = g_rt.process(
        self->handle,
        out_l, (size_t)frames,
        out_r, out_r ? (size_t)frames : 0u,
        side_l, side_l_len,
        side_r, side_r_len,
        &tr,
        in_ev_n > 0 ? self->in_events : NULL, in_ev_n,
        self->out_events, MUD_MAX_CLAP_EVENTS,
        &out_ev_count
    );

    // Emit any outgoing MIDI events into `process->out_events`.
    if (out_ev_count > 0 && process->out_events && process->out_events->try_push) {
        for (uint32_t i = 0; i < out_ev_count; ++i) {
            clap_event_midi_t me;
            memset(&me, 0, sizeof(me));
            me.header.size = sizeof(me);
            me.header.time = self->out_events[i].time;
            me.header.space_id = CLAP_CORE_EVENT_SPACE_ID;
            me.header.type = CLAP_EVENT_MIDI;
            me.port_index = 0;
            me.data[0] = self->out_events[i].midi_data[0];
            me.data[1] = self->out_events[i].midi_data[1];
            me.data[2] = self->out_events[i].midi_data[2];
            process->out_events->try_push(process->out_events, &me.header);
        }
    }

    // Clear any extra host output channels (>2) so silence is deterministic.
    for (uint32_t ch = 2; ch < out_ch; ++ch) {
        if (out_bus->data32[ch]) {
            memset(out_bus->data32[ch], 0, (size_t)frames * sizeof(float));
        }
    }

    // Request main-thread callback if dynamic latency changed.
    if (g_rt.take_latency_changed(self->handle) && self->host && self->host->request_callback) {
        self->host->request_callback(self->host);
    }

    return (clap_process_status)status;
}

static const void* plugin_get_extension(const clap_plugin_t* plugin, const char* id) {
    if (!id) return NULL;
    MudClapInstance* self = (MudClapInstance*)plugin->plugin_data;
    if (strcmp(id, CLAP_EXT_AUDIO_PORTS) == 0) return &g_ext_audio_ports;
    if (strcmp(id, CLAP_EXT_NOTE_PORTS) == 0) return &g_ext_note_ports;
    if (strcmp(id, CLAP_EXT_PARAMS) == 0) return &g_ext_params;
    if (strcmp(id, CLAP_EXT_LATENCY) == 0) return &g_ext_latency;
    if (strcmp(id, CLAP_EXT_TAIL) == 0) return &g_ext_tail;
    if (strcmp(id, CLAP_EXT_STATE) == 0) return &g_ext_state;
    if (strcmp(id, CLAP_EXT_RENDER) == 0) return &g_ext_render;
    if (strcmp(id, CLAP_EXT_PRESET_LOAD) == 0) return &g_ext_preset_load;
    if (strcmp(id, CLAP_EXT_GUI) == 0) {
        return (g_gui_factory || self->gui.attached) ? &g_ext_gui : NULL;
    }
    return NULL;
}

static void plugin_on_main_thread(const clap_plugin_t* plugin) {
    MudClapInstance* self = (MudClapInstance*)plugin->plugin_data;
    if (self->host_latency && self->host_latency->changed) {
        self->host_latency->changed(self->host);
    }
    if (self->gui.attached && self->gui.on_timer) {
        self->gui.on_timer(self->gui.user_data);
    }
}

// --- CLAP Plugin Factory ---

static uint32_t factory_get_plugin_count(const clap_plugin_factory_t* factory) {
    (void)factory;
    return 1;
}

static const clap_plugin_descriptor_t* factory_get_plugin_descriptor(
    const clap_plugin_factory_t* factory,
    uint32_t index
) {
    (void)factory;
    return index == 0 ? &g_descriptor : NULL;
}

static const clap_plugin_t* factory_create_plugin(
    const clap_plugin_factory_t* factory,
    const clap_host_t* host,
    const char* plugin_id
) {
    (void)factory;
    if (!host || !plugin_id || strcmp(plugin_id, g_descriptor.id) != 0) return NULL;
    if (!load_blood_runtime()) return NULL;

    MudClapInstance* self = (MudClapInstance*)calloc(1, sizeof(MudClapInstance));
    if (!self) return NULL;
    self->host = host;
    self->handle = g_rt.create(
        mud_embedded_presets_json_len > 0 ? mud_embedded_presets_json : NULL,
        mud_embedded_presets_json_len
    );
    if (!self->handle) {
        free(self);
        return NULL;
    }
    self->plugin.desc = &g_descriptor;
    self->plugin.plugin_data = self;
    self->plugin.init = plugin_init;
    self->plugin.destroy = plugin_destroy;
    self->plugin.activate = plugin_activate;
    self->plugin.deactivate = plugin_deactivate;
    self->plugin.start_processing = plugin_start_processing;
    self->plugin.stop_processing = plugin_stop_processing;
    self->plugin.reset = plugin_reset;
    self->plugin.process = plugin_process;
    self->plugin.get_extension = plugin_get_extension;
    self->plugin.on_main_thread = plugin_on_main_thread;
    return &self->plugin;
}

static const clap_plugin_factory_t g_plugin_factory = {
    .get_plugin_count = factory_get_plugin_count,
    .get_plugin_descriptor = factory_get_plugin_descriptor,
    .create_plugin = factory_create_plugin,
};

// --- CLAP Preset Discovery Factory ---

static const clap_preset_discovery_provider_descriptor_t g_preset_provider_desc = {
    .clap_version = CLAP_VERSION_INIT,
    .id = MUD_PLUGIN_ID ".presets",
    .name = MUD_PLUGIN_NAME " Presets",
    .vendor = MUD_PLUGIN_VENDOR,
};

static bool preset_provider_init(const clap_preset_discovery_provider_t* provider) {
    if (!provider || !provider->provider_data) return false;
    const clap_preset_discovery_indexer_t* indexer =
        (const clap_preset_discovery_indexer_t*)provider->provider_data;
    if (indexer->declare_filetype) {
        clap_preset_discovery_filetype_t ft;
        memset(&ft, 0, sizeof(ft));
        ft.name = "MUD Preset";
        ft.description = "MUD UTF-8 JSON Preset (.mudpreset)";
        ft.file_extension = "mudpreset";
        indexer->declare_filetype(indexer, &ft);
    }
    if (indexer->declare_location) {
        clap_preset_discovery_location_t loc;
        memset(&loc, 0, sizeof(loc));
        loc.flags = CLAP_PRESET_DISCOVERY_IS_FACTORY_CONTENT;
        loc.name = MUD_PLUGIN_NAME " Factory";
        loc.kind = CLAP_PRESET_DISCOVERY_LOCATION_PLUGIN;
        loc.location = NULL;
        indexer->declare_location(indexer, &loc);
    }
    return true;
}

static void preset_provider_destroy(const clap_preset_discovery_provider_t* provider) {
    free((void*)provider);
}

static bool preset_provider_get_metadata(
    const clap_preset_discovery_provider_t* provider,
    uint32_t location_kind,
    const char* location,
    const clap_preset_discovery_metadata_receiver_t* receiver
) {
    (void)provider;
    (void)location;
    if (!receiver || !receiver->begin_preset) return false;
    if (location_kind == CLAP_PRESET_DISCOVERY_LOCATION_PLUGIN) {
        if (receiver->begin_preset(receiver, "Init", "init")) {
            clap_universal_plugin_id_t pid = { "clap", g_descriptor.id };
            if (receiver->add_plugin_id) receiver->add_plugin_id(receiver, &pid);
            if (receiver->set_flags) receiver->set_flags(receiver, CLAP_PRESET_DISCOVERY_IS_FACTORY_CONTENT);
        }
        return true;
    }
    return false;
}

static const void* preset_provider_get_extension(const clap_preset_discovery_provider_t* provider, const char* id) {
    (void)provider;
    (void)id;
    return NULL;
}

static uint32_t preset_factory_count(const clap_preset_discovery_factory_t* factory) {
    (void)factory;
    return 1;
}

static const clap_preset_discovery_provider_descriptor_t* preset_factory_get_desc(
    const clap_preset_discovery_factory_t* factory,
    uint32_t index
) {
    (void)factory;
    return index == 0 ? &g_preset_provider_desc : NULL;
}

static const clap_preset_discovery_provider_t* preset_factory_create(
    const clap_preset_discovery_factory_t* factory,
    const clap_preset_discovery_indexer_t* indexer,
    const char* provider_id
) {
    (void)factory;
    if (!indexer || !provider_id || strcmp(provider_id, g_preset_provider_desc.id) != 0) return NULL;
    clap_preset_discovery_provider_t* p = (clap_preset_discovery_provider_t*)calloc(1, sizeof(*p));
    if (!p) return NULL;
    p->desc = &g_preset_provider_desc;
    p->provider_data = (void*)indexer;
    p->init = preset_provider_init;
    p->destroy = preset_provider_destroy;
    p->get_metadata = preset_provider_get_metadata;
    p->get_extension = preset_provider_get_extension;
    return p;
}

static const clap_preset_discovery_factory_t g_preset_factory = {
    .count = preset_factory_count,
    .get_descriptor = preset_factory_get_desc,
    .create = preset_factory_create,
};

// --- Entry Functions ---

bool mud_clap_entry_init(const char* plugin_path) {
    (void)plugin_path;
    return load_blood_runtime();
}

void mud_clap_entry_deinit(void) {}

const void* mud_clap_entry_get_factory(const char* factory_id) {
    if (!factory_id) return NULL;
    if (strcmp(factory_id, CLAP_PLUGIN_FACTORY_ID) == 0) return &g_plugin_factory;
    if (strcmp(factory_id, CLAP_PRESET_DISCOVERY_FACTORY_ID) == 0) return &g_preset_factory;
    return NULL;
}
