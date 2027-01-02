// Thin C11 CLAP v1.2 entry shim bridging MIT `clap` + `clap-wrapper` to the
// pure-Blood `pkg/mud_plugin` runtime and `pkg/mud_ui` + `host/ui` GUI bridge.
// Zero JUCE dependencies.

#include "mud_clap_abi.h"
#include "mud_gui_hooks.h"

#include <clap/clap.h>
#include <clap/ext/gui.h>
#include <clap/ext/preset-load.h>
#include <clap/ext/timer-support.h>
#include <clap/factory/preset-discovery.h>

#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#ifdef _WIN32
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#else
#include <pthread.h>
#include <stdatomic.h>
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

// --- Cross-platform lightweight mutex ---

#ifdef _WIN32
typedef CRITICAL_SECTION MudMutex;
static inline void mud_mutex_init(MudMutex* m)    { InitializeCriticalSection(m); }
static inline void mud_mutex_destroy(MudMutex* m) { DeleteCriticalSection(m); }
static inline void mud_mutex_lock(MudMutex* m)    { EnterCriticalSection(m); }
static inline void mud_mutex_unlock(MudMutex* m)  { LeaveCriticalSection(m); }

typedef volatile LONG64 mud_atomic_u64;
typedef volatile LONG   mud_atomic_u32;
static inline uint64_t mud_a64_load(const mud_atomic_u64* p) {
    return (uint64_t)InterlockedCompareExchange64((volatile LONG64*)p, 0, 0);
}
static inline void mud_a64_store(mud_atomic_u64* p, uint64_t v) {
    InterlockedExchange64(p, (LONG64)v);
}
static inline uint32_t mud_a32_load_acq(const mud_atomic_u32* p) {
    return (uint32_t)InterlockedCompareExchange((volatile LONG*)p, 0, 0);
}
static inline uint32_t mud_a32_load_rlx(const mud_atomic_u32* p) {
    return (uint32_t)InterlockedCompareExchange((volatile LONG*)p, 0, 0);
}
static inline void mud_a32_store_rel(mud_atomic_u32* p, uint32_t v) {
    InterlockedExchange(p, (LONG)v);
}
static inline uint32_t mud_a32_xchg(mud_atomic_u32* p, uint32_t v) {
    return (uint32_t)InterlockedExchange(p, (LONG)v);
}
#else
typedef pthread_mutex_t MudMutex;
static inline void mud_mutex_init(MudMutex* m)    { pthread_mutex_init(m, NULL); }
static inline void mud_mutex_destroy(MudMutex* m) { pthread_mutex_destroy(m); }
static inline void mud_mutex_lock(MudMutex* m)    { pthread_mutex_lock(m); }
static inline void mud_mutex_unlock(MudMutex* m)  { pthread_mutex_unlock(m); }

typedef _Atomic uint64_t mud_atomic_u64;
typedef _Atomic uint32_t mud_atomic_u32;
static inline uint64_t mud_a64_load(const mud_atomic_u64* p) {
    return atomic_load_explicit((_Atomic uint64_t*)p, memory_order_relaxed);
}
static inline void mud_a64_store(mud_atomic_u64* p, uint64_t v) {
    atomic_store_explicit(p, v, memory_order_relaxed);
}
static inline uint32_t mud_a32_load_acq(const mud_atomic_u32* p) {
    return atomic_load_explicit((_Atomic uint32_t*)p, memory_order_acquire);
}
static inline uint32_t mud_a32_load_rlx(const mud_atomic_u32* p) {
    return atomic_load_explicit((_Atomic uint32_t*)p, memory_order_relaxed);
}
static inline void mud_a32_store_rel(mud_atomic_u32* p, uint32_t v) {
    atomic_store_explicit(p, v, memory_order_release);
}
static inline uint32_t mud_a32_xchg(mud_atomic_u32* p, uint32_t v) {
    return atomic_exchange_explicit(p, v, memory_order_acq_rel);
}
#endif

static inline uint64_t f64_to_bits(double v) {
    uint64_t b = 0;
    memcpy(&b, &v, sizeof(b));
    return b;
}

static inline double bits_to_f64(uint64_t b) {
    double v = 0.0;
    memcpy(&v, &b, sizeof(v));
    return v;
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
    uint64_t (*params_json)(uint8_t*, size_t);
    uint32_t (*param_get_plain)(uint64_t, uint32_t, double*);
    uint32_t (*param_set_plain)(uint64_t, uint32_t, double, double*);
    uint64_t (*preset_catalog_json)(uint64_t, uint8_t*, size_t);
    int32_t  (*preset_action)(uint64_t, const uint8_t*, size_t, const uint8_t*, size_t, uint8_t*, size_t, uint64_t*);
    uint32_t (*analysis_pop)(uint64_t, MudClapAnalysisOut*);
    uint32_t (*telemetry_read)(uint64_t, float*, size_t);
} MudClapVtable;

static MudClapVtable g_rt = {0};
static bool g_rt_loaded = false;
static mud_gui_factory_fn g_gui_factory = NULL;
#if defined(MUD_KERNEL_DLL) && defined(_WIN32)
static HMODULE g_blood_mod = NULL;
#endif

void mud_gui_set_factory(mud_gui_factory_fn factory) {
    g_gui_factory = factory;
}

static void* resolve_blood_symbol_impl(const char* sym_name) {
    if (!sym_name) return NULL;
#if defined(MUD_KERNEL_DLL) && defined(_WIN32)
    return g_blood_mod ? (void*)GetProcAddress(g_blood_mod, sym_name) : NULL;
#else
    (void)sym_name;
    return NULL;
#endif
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
    if (!mod) {
        fprintf(stderr, "mud_clap: LoadLibraryW failed (err=%lu)\n", (unsigned long)GetLastError());
        return false;
    }
    g_blood_mod = mod;

    // Permanently pin the Blood DLL so DAW FreeLibrary calls never unload TLS state.
    HMODULE pinned = NULL;
    GetModuleHandleExW(
        GET_MODULE_HANDLE_EX_FLAG_PIN | GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS,
        (LPCWSTR)GetProcAddress(mod, "mud_clap_create"),
        &pinned
    );

    #define BIND_RT(field, sym) \
        do { \
            FARPROC _p = GetProcAddress(mod, sym); \
            if (!_p) { \
                fprintf(stderr, "mud_clap: missing Blood export '%s'\n", sym); \
                return false; \
            } \
            memcpy(&g_rt.field, &_p, sizeof(g_rt.field)); \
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
    BIND_RT(params_json, "mud_clap_params_json");
    BIND_RT(param_get_plain, "mud_clap_param_get_plain");
    BIND_RT(param_set_plain, "mud_clap_param_set_plain");
    BIND_RT(preset_catalog_json, "mud_clap_preset_catalog_json");
    BIND_RT(preset_action, "mud_clap_preset_action");
    BIND_RT(analysis_pop, "mud_clap_analysis_pop");
    BIND_RT(telemetry_read, "mud_clap_telemetry_read");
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
    g_rt.params_json = mud_clap_params_json;
    g_rt.param_get_plain = mud_clap_param_get_plain;
    g_rt.param_set_plain = mud_clap_param_set_plain;
    g_rt.preset_catalog_json = mud_clap_preset_catalog_json;
    g_rt.preset_action = mud_clap_preset_action;
    g_rt.analysis_pop = mud_clap_analysis_pop;
    g_rt.telemetry_read = mud_clap_telemetry_read;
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

// --- UI -> Host/Audio Lock-Free Parameter Gesture Ring ---

#define MUD_MAX_CLAP_EVENTS 2048
#define MUD_UI_QUEUE_CAP    512  // power of 2
#define MUD_MAX_PARAMS_C    128
#define MUD_MAX_TELEMETRY_C 32

enum {
    MUD_UI_GESTURE_BEGIN = 1,
    MUD_UI_GESTURE_VALUE = 2,
    MUD_UI_GESTURE_END   = 3,
};

typedef struct MudUiGestureItem {
    uint32_t kind;
    uint32_t param_id;
    double   clap_value;
} MudUiGestureItem;

typedef struct MudAnalysisSeqlock {
    mud_atomic_u32     seq;
    MudClapAnalysisOut data;
} MudAnalysisSeqlock;

typedef struct MudTelemetrySeqlock {
    mud_atomic_u32 seq;
    uint32_t       count;
    float          values[MUD_MAX_TELEMETRY_C];
} MudTelemetrySeqlock;

// --- Per-Instance Wrapper ---

typedef struct MudClapInstance {
    clap_plugin_t                   plugin;
    const clap_host_t*              host;
    const clap_host_latency_t*      host_latency;
    const clap_host_params_t*       host_params;
    const clap_host_gui_t*          host_gui;
    const clap_host_timer_support_t* host_timer;
    uint64_t                        handle;
    bool                            is_offline;

    // Guards `self->handle` so concurrent audio + main/UI threads never race
    // on Blood `std.hot.box_take` / `box_put`. Hot UI reads use wait-free caches below.
    MudMutex rt_mutex;

    // Wait-free plain parameter cache for 60 Hz UI reads
    uint32_t          user_param_count;
    mud_atomic_u64    plain_params[MUD_MAX_PARAMS_C];

    // Lock-free SPSC queue for UI -> CLAP host gesture & value emission
    MudUiGestureItem  ui_q[MUD_UI_QUEUE_CAP];
    mud_atomic_u32    ui_q_write;
    mud_atomic_u32    ui_q_read;

    // Lock-free seqlock carrying latest audio analysis snapshot & custom telemetry to 60 Hz UI thread
    MudAnalysisSeqlock  analysis_ex;
    MudTelemetrySeqlock telemetry_ex;

    // Pre-allocated RT event staging arrays (zero allocations in process())
    MudClapEvent in_events[MUD_MAX_CLAP_EVENTS];
    MudClapEvent out_events[MUD_MAX_CLAP_EVENTS];

    // Pre-allocated scratch buffers
    float* scratch_l;
    float* scratch_r;
    size_t scratch_cap;

    // Live CLAP_EXT_GUI callbacks and optional CLAP host timer
    mud_gui_host_t      gui_host;
    mud_gui_callbacks_t gui;
    clap_id             gui_timer_id;
    bool                gui_timer_registered;
    mud_atomic_u32      latency_dirty;
} MudClapInstance;

static void sync_plain_param_cache_locked(MudClapInstance* self) {
    for (uint32_t i = 0; i < self->user_param_count && i < MUD_MAX_PARAMS_C; ++i) {
        double v = 0.0;
        if (g_rt.param_get_plain(self->handle, i, &v)) {
            mud_a64_store(&self->plain_params[i], f64_to_bits(v));
        }
    }
}

static bool ui_queue_push(MudClapInstance* self, uint32_t kind, uint32_t param_id, double clap_value) {
    const uint32_t w = mud_a32_load_rlx(&self->ui_q_write);
    const uint32_t r = mud_a32_load_acq(&self->ui_q_read);
    if ((w - r) >= MUD_UI_QUEUE_CAP) return false;
    self->ui_q[w & (MUD_UI_QUEUE_CAP - 1u)] = (MudUiGestureItem){
        .kind = kind,
        .param_id = param_id,
        .clap_value = clap_value,
    };
    mud_a32_store_rel(&self->ui_q_write, w + 1u);
    return true;
}

static void drain_ui_queue_to_host(MudClapInstance* self, const clap_output_events_t* out) {
    if (!out || !out->try_push) return;
    uint32_t r = mud_a32_load_rlx(&self->ui_q_read);
    const uint32_t w = mud_a32_load_acq(&self->ui_q_write);
    while (r != w) {
        const MudUiGestureItem item = self->ui_q[r & (MUD_UI_QUEUE_CAP - 1u)];
        if (item.kind == MUD_UI_GESTURE_BEGIN || item.kind == MUD_UI_GESTURE_END) {
            clap_event_param_gesture_t ge;
            memset(&ge, 0, sizeof(ge));
            ge.header.size = sizeof(ge);
            ge.header.time = 0;
            ge.header.space_id = CLAP_CORE_EVENT_SPACE_ID;
            ge.header.type = (item.kind == MUD_UI_GESTURE_BEGIN)
                ? CLAP_EVENT_PARAM_GESTURE_BEGIN
                : CLAP_EVENT_PARAM_GESTURE_END;
            ge.param_id = item.param_id;
            if (!out->try_push(out, &ge.header)) break;
        } else if (item.kind == MUD_UI_GESTURE_VALUE) {
            clap_event_param_value_t ve;
            memset(&ve, 0, sizeof(ve));
            ve.header.size = sizeof(ve);
            ve.header.time = 0;
            ve.header.space_id = CLAP_CORE_EVENT_SPACE_ID;
            ve.header.type = CLAP_EVENT_PARAM_VALUE;
            ve.param_id = item.param_id;
            ve.cookie = NULL;
            ve.note_id = -1;
            ve.port_index = -1;
            ve.channel = -1;
            ve.key = -1;
            ve.value = item.clap_value;
            if (!out->try_push(out, &ve.header)) break;
        }
        ++r;
    }
    mud_a32_store_rel(&self->ui_q_read, r);
}

static void publish_analysis_seqlock(MudClapInstance* self, const MudClapAnalysisOut* snap) {
    uint32_t s = mud_a32_load_rlx(&self->analysis_ex.seq);
    mud_a32_store_rel(&self->analysis_ex.seq, s + 1u);
    self->analysis_ex.data = *snap;
    mud_a32_store_rel(&self->analysis_ex.seq, s + 2u);
}

static int32_t read_analysis_seqlock(MudClapInstance* self, MudClapAnalysisOut* out) {
    if (!self || !out) return 0;
    for (int attempt = 0; attempt < 4; ++attempt) {
        uint32_t s1 = mud_a32_load_acq(&self->analysis_ex.seq);
        if (s1 == 0u || (s1 & 1u) != 0u) return 0;
        MudClapAnalysisOut tmp = self->analysis_ex.data;
        uint32_t s2 = mud_a32_load_acq(&self->analysis_ex.seq);
        if (s1 == s2) {
            *out = tmp;
            return tmp.live ? 1 : 0;
        }
    }
    return 0;
}

static void publish_telemetry_seqlock(MudClapInstance* self, const float* vals, uint32_t count) {
    uint32_t n = count <= MUD_MAX_TELEMETRY_C ? count : MUD_MAX_TELEMETRY_C;
    uint32_t s = mud_a32_load_rlx(&self->telemetry_ex.seq);
    mud_a32_store_rel(&self->telemetry_ex.seq, s + 1u);
    self->telemetry_ex.count = n;
    if (n > 0u && vals) {
        memcpy(self->telemetry_ex.values, vals, (size_t)n * sizeof(float));
    }
    mud_a32_store_rel(&self->telemetry_ex.seq, s + 2u);
}

static uint32_t read_telemetry_seqlock(MudClapInstance* self, float* out, size_t max_count) {
    if (!self || !out || max_count == 0u) return 0u;
    for (int attempt = 0; attempt < 4; ++attempt) {
        uint32_t s1 = mud_a32_load_acq(&self->telemetry_ex.seq);
        if (s1 == 0u || (s1 & 1u) != 0u) return 0u;
        uint32_t cnt = self->telemetry_ex.count;
        if (cnt > MUD_MAX_TELEMETRY_C) cnt = MUD_MAX_TELEMETRY_C;
        float tmp[MUD_MAX_TELEMETRY_C];
        if (cnt > 0u) {
            memcpy(tmp, self->telemetry_ex.values, (size_t)cnt * sizeof(float));
        }
        uint32_t s2 = mud_a32_load_acq(&self->telemetry_ex.seq);
        if (s1 == s2) {
            uint32_t n = (size_t)cnt <= max_count ? cnt : (uint32_t)max_count;
            if (n > 0u) {
                memcpy(out, tmp, (size_t)n * sizeof(float));
            }
            return n;
        }
    }
    return 0u;
}

// --- `mud_gui_host_t` Callbacks ---

static uint64_t gui_host_get_params_json(void* host_ctx, uint8_t* out_buf, size_t out_cap) {
    (void)host_ctx;
    if (!g_rt.params_json) return 0;
    return g_rt.params_json(out_buf, out_cap);
}

static double gui_host_get_param_plain(void* host_ctx, uint32_t param_index) {
    MudClapInstance* self = (MudClapInstance*)host_ctx;
    if (!self || param_index >= self->user_param_count || param_index >= MUD_MAX_PARAMS_C) return 0.0;
    return bits_to_f64(mud_a64_load(&self->plain_params[param_index]));
}

static void gui_host_set_param_begin(void* host_ctx, uint32_t param_index) {
    MudClapInstance* self = (MudClapInstance*)host_ctx;
    if (!self || param_index >= self->user_param_count) return;
    ui_queue_push(self, MUD_UI_GESTURE_BEGIN, param_index, 0.0);
    if (self->host_params && self->host_params->request_flush) {
        self->host_params->request_flush(self->host);
    }
}

static void gui_host_set_param_value(void* host_ctx, uint32_t param_index, double plain_value) {
    MudClapInstance* self = (MudClapInstance*)host_ctx;
    if (!self || param_index >= self->user_param_count || param_index >= MUD_MAX_PARAMS_C) return;
    double clap_val = plain_value;
    mud_mutex_lock(&self->rt_mutex);
    if (g_rt.param_set_plain(self->handle, param_index, plain_value, &clap_val)) {
        double actual_plain = plain_value;
        g_rt.param_get_plain(self->handle, param_index, &actual_plain);
        mud_a64_store(&self->plain_params[param_index], f64_to_bits(actual_plain));
    }
    mud_mutex_unlock(&self->rt_mutex);
    ui_queue_push(self, MUD_UI_GESTURE_VALUE, param_index, clap_val);
    if (self->host_params && self->host_params->request_flush) {
        self->host_params->request_flush(self->host);
    }
}

static void gui_host_set_param_end(void* host_ctx, uint32_t param_index) {
    MudClapInstance* self = (MudClapInstance*)host_ctx;
    if (!self || param_index >= self->user_param_count) return;
    ui_queue_push(self, MUD_UI_GESTURE_END, param_index, 0.0);
    if (self->host_params && self->host_params->request_flush) {
        self->host_params->request_flush(self->host);
    }
}

static size_t gui_host_get_preset_catalog_json(void* host_ctx, uint8_t* out_buf, size_t out_cap) {
    MudClapInstance* self = (MudClapInstance*)host_ctx;
    if (!self || !out_buf || out_cap == 0) return 0;
    mud_mutex_lock(&self->rt_mutex);
    uint64_t n = g_rt.preset_catalog_json(self->handle, out_buf, out_cap);
    mud_mutex_unlock(&self->rt_mutex);
    return (size_t)(n <= out_cap ? n : out_cap);
}

static int32_t gui_host_preset_action(
    void*       host_ctx,
    const char* action,
    const char* arg,
    uint8_t*    out_buf,
    size_t      out_cap,
    uint64_t*   out_len
) {
    MudClapInstance* self = (MudClapInstance*)host_ctx;
    if (!self || !action) return 0;
    uint64_t written = 0;
    mud_mutex_lock(&self->rt_mutex);
    int32_t flags = g_rt.preset_action(
        self->handle,
        (const uint8_t*)action, strlen(action),
        arg ? (const uint8_t*)arg : NULL, arg ? strlen(arg) : 0,
        out_buf, out_cap, &written
    );
    if ((flags & 1) != 0) {
        sync_plain_param_cache_locked(self);
    }
    mud_mutex_unlock(&self->rt_mutex);
    if (out_len) *out_len = written;
    if ((flags & 1) != 0 && self->host_params && self->host_params->rescan) {
        self->host_params->rescan(self->host, CLAP_PARAM_RESCAN_VALUES);
    }
    return flags;
}

static int32_t gui_host_get_analysis_snapshot(void* host_ctx, MudClapAnalysisOut* out_snap) {
    MudClapInstance* self = (MudClapInstance*)host_ctx;
    return read_analysis_seqlock(self, out_snap);
}

static uint32_t gui_host_read_telemetry(void* host_ctx, float* out_buf, size_t max_count) {
    MudClapInstance* self = (MudClapInstance*)host_ctx;
    return read_telemetry_seqlock(self, out_buf, max_count);
}

static int32_t gui_host_request_resize(void* host_ctx, uint32_t width, uint32_t height) {
    MudClapInstance* self = (MudClapInstance*)host_ctx;
    if (!self || !self->host_gui || !self->host_gui->request_resize) return 0;
    return self->host_gui->request_resize(self->host, width, height) ? 1 : 0;
}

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
    mud_mutex_lock(&self->rt_mutex);
    uint32_t n = g_rt.audio_ports_count(self->handle, is_input ? 1u : 0u);
    mud_mutex_unlock(&self->rt_mutex);
    return n;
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
    mud_mutex_lock(&self->rt_mutex);
    uint32_t ok = g_rt.audio_ports_get(self->handle, index, is_input ? 1u : 0u, &raw);
    mud_mutex_unlock(&self->rt_mutex);
    if (!ok) return false;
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
    mud_mutex_lock(&self->rt_mutex);
    uint32_t n = g_rt.note_ports_count(self->handle, is_input ? 1u : 0u);
    mud_mutex_unlock(&self->rt_mutex);
    return n;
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
    mud_mutex_lock(&self->rt_mutex);
    uint32_t ok = g_rt.note_ports_get(self->handle, index, is_input ? 1u : 0u, &raw);
    mud_mutex_unlock(&self->rt_mutex);
    if (!ok) return false;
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
    mud_mutex_lock(&self->rt_mutex);
    uint32_t n = g_rt.params_count(self->handle);
    mud_mutex_unlock(&self->rt_mutex);
    return n;
}

static bool ext_params_get_info(
    const clap_plugin_t* plugin,
    uint32_t param_index,
    clap_param_info_t* info
) {
    MudClapInstance* self = (MudClapInstance*)plugin->plugin_data;
    MudClapParamInfo raw;
    memset(&raw, 0, sizeof(raw));
    mud_mutex_lock(&self->rt_mutex);
    uint32_t ok = g_rt.params_get_info(self->handle, param_index, &raw);
    mud_mutex_unlock(&self->rt_mutex);
    if (!ok) return false;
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
    mud_mutex_lock(&self->rt_mutex);
    uint32_t ok = g_rt.params_get_value(self->handle, param_id, &val);
    mud_mutex_unlock(&self->rt_mutex);
    if (!ok) return false;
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
    mud_mutex_lock(&self->rt_mutex);
    uint32_t ok = g_rt.params_value_to_text(
        self->handle, param_id, value, (uint8_t*)out_buffer, (size_t)out_buffer_capacity
    );
    mud_mutex_unlock(&self->rt_mutex);
    return ok != 0;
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
    mud_mutex_lock(&self->rt_mutex);
    uint32_t ok = g_rt.params_text_to_value(
        self->handle, param_id, (const uint8_t*)param_value_text, strlen(param_value_text), &val
    );
    mud_mutex_unlock(&self->rt_mutex);
    if (!ok) return false;
    *out_value = val;
    return true;
}

static void ext_params_flush(
    const clap_plugin_t* plugin,
    const clap_input_events_t* in,
    const clap_output_events_t* out
) {
    MudClapInstance* self = (MudClapInstance*)plugin->plugin_data;
    const size_t n = collect_clap_events(in, self->in_events, MUD_MAX_CLAP_EVENTS);
    mud_mutex_lock(&self->rt_mutex);
    if (n > 0) {
        g_rt.params_flush(self->handle, self->in_events, n);
        sync_plain_param_cache_locked(self);
    }
    mud_mutex_unlock(&self->rt_mutex);
    drain_ui_queue_to_host(self, out);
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
    mud_mutex_lock(&self->rt_mutex);
    uint32_t lat = g_rt.latency_get(self->handle);
    mud_mutex_unlock(&self->rt_mutex);
    return lat;
}

static const clap_plugin_latency_t g_ext_latency = {
    .get = ext_latency_get,
};

static uint32_t ext_tail_get(const clap_plugin_t* plugin) {
    MudClapInstance* self = (MudClapInstance*)plugin->plugin_data;
    mud_mutex_lock(&self->rt_mutex);
    uint32_t tail = g_rt.tail_get(self->handle);
    mud_mutex_unlock(&self->rt_mutex);
    return tail;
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
    mud_mutex_lock(&self->rt_mutex);
    const uint64_t needed = g_rt.state_save(self->handle, NULL, 0);
    if (needed == 0 || needed > (16u * 1024u * 1024u)) {
        mud_mutex_unlock(&self->rt_mutex);
        return false;
    }
    uint8_t* buf = (uint8_t*)malloc((size_t)needed);
    if (!buf) {
        mud_mutex_unlock(&self->rt_mutex);
        return false;
    }
    g_rt.state_save(self->handle, buf, (size_t)needed);
    mud_mutex_unlock(&self->rt_mutex);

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
    mud_mutex_lock(&self->rt_mutex);
    const bool ok = g_rt.state_load(self->handle, len > 0 ? buf : NULL, len) != 0;
    if (ok) sync_plain_param_cache_locked(self);
    mud_mutex_unlock(&self->rt_mutex);
    free(buf);
    if (ok) {
        if (self->host_params && self->host_params->rescan) {
            self->host_params->rescan(self->host, CLAP_PARAM_RESCAN_VALUES);
        }
        if (self->gui.attached && self->gui.notify_params_changed) {
            self->gui.notify_params_changed(self->gui.user_data);
        }
        if (self->gui.attached && self->gui.notify_presets_changed) {
            self->gui.notify_presets_changed(self->gui.user_data);
        }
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
    mud_mutex_lock(&self->rt_mutex);
    const bool ok = g_rt.preset_load(self->handle, location_kind, loc_ptr, loc_len, key_ptr, key_len) != 0;
    if (ok) sync_plain_param_cache_locked(self);
    mud_mutex_unlock(&self->rt_mutex);
    if (ok) {
        if (self->host_params && self->host_params->rescan) {
            self->host_params->rescan(self->host, CLAP_PARAM_RESCAN_VALUES);
        }
        if (self->gui.attached && self->gui.notify_params_changed) {
            self->gui.notify_params_changed(self->gui.user_data);
        }
        if (self->gui.attached && self->gui.notify_presets_changed) {
            self->gui.notify_presets_changed(self->gui.user_data);
        }
    }
    return ok;
}

static const clap_plugin_preset_load_t g_ext_preset_load = {
    .from_location = ext_preset_load_from_location,
};

// --- Timer Support Extension (drives 60 Hz UI ticks on Linux X11 / CLAP hosts) ---

static void ext_timer_on_timer(const clap_plugin_t* plugin, clap_id timer_id) {
    MudClapInstance* self = (MudClapInstance*)plugin->plugin_data;
    if (self->gui_timer_registered && timer_id == self->gui_timer_id) {
        if (self->gui.attached && self->gui.on_timer) {
            self->gui.on_timer(self->gui.user_data);
        }
    }
}

static const clap_plugin_timer_support_t g_ext_timer_support = {
    .on_timer = ext_timer_on_timer,
};

// --- GUI Extension (`CLAP_EXT_GUI` wired to `pkg/mud_ui` + `host/ui/`) ---

static const char* platform_window_api(void) {
#if defined(__APPLE__)
    return CLAP_WINDOW_API_COCOA;
#elif defined(_WIN32)
    return CLAP_WINDOW_API_WIN32;
#else
    return CLAP_WINDOW_API_X11;
#endif
}

static bool ext_gui_is_api_supported(const clap_plugin_t* plugin, const char* api, bool is_floating) {
    MudClapInstance* self = (MudClapInstance*)plugin->plugin_data;
    if (self->gui.attached && self->gui.is_api_supported) {
        return self->gui.is_api_supported(self->gui.user_data, api, is_floating);
    }
    if (!g_gui_factory || is_floating || !api) return false;
    return strcmp(api, platform_window_api()) == 0;
}

static bool ext_gui_get_preferred_api(const clap_plugin_t* plugin, const char** api, bool* is_floating) {
    MudClapInstance* self = (MudClapInstance*)plugin->plugin_data;
    if (!self->gui.attached && !g_gui_factory) return false;
    if (is_floating) *is_floating = false;
    if (api) *api = platform_window_api();
    return true;
}

static bool ext_gui_create(const clap_plugin_t* plugin, const char* api, bool is_floating) {
    MudClapInstance* self = (MudClapInstance*)plugin->plugin_data;
    if (!ext_gui_is_api_supported(plugin, api, is_floating)) return false;
    if (self->gui.attached) {
        // Recreate cleanly if a host calls create() without destroy().
        if (self->gui.destroy) self->gui.destroy(self->gui.user_data);
        memset(&self->gui, 0, sizeof(self->gui));
    }
    if (!g_gui_factory) return false;
    if (!g_gui_factory(
            self->handle,
            &self->gui_host,
            mud_embedded_editor_json,
            mud_embedded_editor_json_len,
            &self->gui)) {
        memset(&self->gui, 0, sizeof(self->gui));
        return false;
    }
    if (!self->gui.attached) return false;
#if defined(__linux__)
    if (self->host_timer && self->host_timer->register_timer && !self->gui_timer_registered) {
        clap_id tid = CLAP_INVALID_ID;
        if (self->host_timer->register_timer(self->host, 16u, &tid)) {
            self->gui_timer_id = tid;
            self->gui_timer_registered = true;
        }
    }
#endif
    return true;
}

static void ext_gui_destroy(const clap_plugin_t* plugin) {
    MudClapInstance* self = (MudClapInstance*)plugin->plugin_data;
    if (self->gui_timer_registered && self->host_timer && self->host_timer->unregister_timer) {
        self->host_timer->unregister_timer(self->host, self->gui_timer_id);
    }
    self->gui_timer_registered = false;
    self->gui_timer_id = CLAP_INVALID_ID;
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
#if defined(__APPLE__)
    void* handle = window->cocoa;
#elif defined(_WIN32)
    void* handle = window->win32;
#else
    void* handle = (void*)(uintptr_t)window->x11;
#endif
    return self->gui.set_parent(self->gui.user_data, window->api, handle);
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
        self->host_gui = (const clap_host_gui_t*)self->host->get_extension(self->host, CLAP_EXT_GUI);
        self->host_timer = (const clap_host_timer_support_t*)self->host->get_extension(self->host, CLAP_EXT_TIMER_SUPPORT);
    }
    mud_mutex_lock(&self->rt_mutex);
    bool ok = g_rt.init(self->handle) != 0;
    // Count user params (excluding synthetic CLAP bypass param if present)
    uint32_t total = g_rt.params_count(self->handle);
    uint32_t user_n = 0;
    for (uint32_t i = 0; i < total; ++i) {
        MudClapParamInfo pi;
        memset(&pi, 0, sizeof(pi));
        if (g_rt.params_get_info(self->handle, i, &pi) && (pi.flags & CLAP_PARAM_IS_BYPASS) == 0u) {
            user_n++;
        }
    }
    self->user_param_count = user_n <= MUD_MAX_PARAMS_C ? user_n : MUD_MAX_PARAMS_C;
    sync_plain_param_cache_locked(self);
    mud_mutex_unlock(&self->rt_mutex);
    return ok;
}

static void plugin_destroy(const clap_plugin_t* plugin) {
    MudClapInstance* self = (MudClapInstance*)plugin->plugin_data;
    ext_gui_destroy(plugin);
    mud_mutex_lock(&self->rt_mutex);
    if (self->handle) {
        g_rt.destroy(self->handle);
        self->handle = 0;
    }
    mud_mutex_unlock(&self->rt_mutex);
    mud_mutex_destroy(&self->rt_mutex);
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
    mud_mutex_lock(&self->rt_mutex);
    bool ok = g_rt.activate(self->handle, sample_rate, min_frames_count, max_frames_count) != 0;
    mud_mutex_unlock(&self->rt_mutex);
    if (ok) {
        publish_telemetry_seqlock(self, NULL, 0u);
    }
    return ok;
}

static void plugin_deactivate(const clap_plugin_t* plugin) {
    MudClapInstance* self = (MudClapInstance*)plugin->plugin_data;
    mud_mutex_lock(&self->rt_mutex);
    g_rt.deactivate(self->handle);
    mud_mutex_unlock(&self->rt_mutex);
}

static bool plugin_start_processing(const clap_plugin_t* plugin) {
    MudClapInstance* self = (MudClapInstance*)plugin->plugin_data;
    mud_mutex_lock(&self->rt_mutex);
    bool ok = g_rt.start_processing(self->handle) != 0;
    mud_mutex_unlock(&self->rt_mutex);
    return ok;
}

static void plugin_stop_processing(const clap_plugin_t* plugin) {
    MudClapInstance* self = (MudClapInstance*)plugin->plugin_data;
    mud_mutex_lock(&self->rt_mutex);
    g_rt.stop_processing(self->handle);
    mud_mutex_unlock(&self->rt_mutex);
}

static void plugin_reset(const clap_plugin_t* plugin) {
    MudClapInstance* self = (MudClapInstance*)plugin->plugin_data;
    mud_mutex_lock(&self->rt_mutex);
    g_rt.reset(self->handle);
    mud_mutex_unlock(&self->rt_mutex);
    publish_telemetry_seqlock(self, NULL, 0u);
}

static clap_process_status plugin_process(const clap_plugin_t* plugin, const clap_process_t* process) {
    MudClapInstance* self = (MudClapInstance*)plugin->plugin_data;
    if (!process) return CLAP_PROCESS_ERROR;

    // Emit any UI-originated parameter gestures/values to the host DAW first.
    drain_ui_queue_to_host(self, process->out_events);

    const uint32_t frames = process->frames_count;
    const size_t in_ev_n = collect_clap_events(process->in_events, self->in_events, MUD_MAX_CLAP_EVENTS);

    if (frames == 0 || process->audio_outputs_count == 0 || !process->audio_outputs || !process->audio_outputs[0].data32) {
        if (in_ev_n > 0) {
            mud_mutex_lock(&self->rt_mutex);
            g_rt.params_flush(self->handle, self->in_events, in_ev_n);
            sync_plain_param_cache_locked(self);
            mud_mutex_unlock(&self->rt_mutex);
        }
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
    MudClapAnalysisOut snap;
    bool has_snap = false;
    float telem_buf[MUD_MAX_TELEMETRY_C];
    uint32_t telem_n = 0u;
    bool lat_changed = false;

    mud_mutex_lock(&self->rt_mutex);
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
    if (in_ev_n > 0) {
        sync_plain_param_cache_locked(self);
    }
    if (g_rt.analysis_pop(self->handle, &snap)) {
        has_snap = true;
    }
    if (g_rt.telemetry_read) {
        telem_n = g_rt.telemetry_read(self->handle, telem_buf, MUD_MAX_TELEMETRY_C);
    }
    if (g_rt.take_latency_changed(self->handle)) {
        lat_changed = true;
    }
    mud_mutex_unlock(&self->rt_mutex);

    if (has_snap) {
        publish_analysis_seqlock(self, &snap);
    }
    if (telem_n > 0u) {
        publish_telemetry_seqlock(self, telem_buf, telem_n);
    }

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

    if (lat_changed) {
        mud_a32_store_rel(&self->latency_dirty, 1u);
        if (self->host && self->host->request_callback) {
            self->host->request_callback(self->host);
        }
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
    if (strcmp(id, CLAP_EXT_TIMER_SUPPORT) == 0) return &g_ext_timer_support;
    if (strcmp(id, CLAP_EXT_GUI) == 0) {
        return (g_gui_factory || self->gui.attached) ? &g_ext_gui : NULL;
    }
    return NULL;
}

static void plugin_on_main_thread(const clap_plugin_t* plugin) {
    MudClapInstance* self = (MudClapInstance*)plugin->plugin_data;
    if (mud_a32_xchg(&self->latency_dirty, 0u) != 0u) {
        if (self->host_latency && self->host_latency->changed) {
            self->host_latency->changed(self->host);
        }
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
    mud_mutex_init(&self->rt_mutex);
    self->host = host;
    self->gui_timer_id = CLAP_INVALID_ID;
    self->handle = g_rt.create(
        mud_embedded_presets_json_len > 0 ? mud_embedded_presets_json : NULL,
        mud_embedded_presets_json_len
    );
    if (!self->handle) {
        mud_mutex_destroy(&self->rt_mutex);
        free(self);
        return NULL;
    }

    self->gui_host.host_ctx = self;
    self->gui_host.plugin_id = g_descriptor.id;
    self->gui_host.plugin_name = g_descriptor.name;
    self->gui_host.get_params_json = gui_host_get_params_json;
    self->gui_host.get_param_plain = gui_host_get_param_plain;
    self->gui_host.set_param_begin = gui_host_set_param_begin;
    self->gui_host.set_param_value = gui_host_set_param_value;
    self->gui_host.set_param_end = gui_host_set_param_end;
    self->gui_host.get_preset_catalog_json = gui_host_get_preset_catalog_json;
    self->gui_host.preset_action = gui_host_preset_action;
    self->gui_host.get_analysis_snapshot = gui_host_get_analysis_snapshot;
    self->gui_host.read_telemetry = gui_host_read_telemetry;
    self->gui_host.request_resize = gui_host_request_resize;
    self->gui_host.resolve_blood_symbol = resolve_blood_symbol_impl;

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
    if (!load_blood_runtime()) return false;
    mud_gui_bridge_register();
    return true;
}

void mud_clap_entry_deinit(void) {}

const void* mud_clap_entry_get_factory(const char* factory_id) {
    if (!factory_id) return NULL;
    if (strcmp(factory_id, CLAP_PLUGIN_FACTORY_ID) == 0) return &g_plugin_factory;
    if (strcmp(factory_id, CLAP_PRESET_DISCOVERY_FACTORY_ID) == 0) return &g_preset_factory;
    return NULL;
}
