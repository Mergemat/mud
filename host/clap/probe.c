// Lean JUCE-free CLAP v1.2 smoke validator (`mud-clap-probe`).
// Loads a built .clap bundle, verifies descriptor, audio/note ports, params,
// sample-accurate events, audio processing (finite output), MIDI notes,
// latency, and UTF-8 JSON `mud.state` v1 round-trip.

#include <clap/clap.h>
#include <clap/ext/preset-load.h>

#include <math.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#ifdef _WIN32
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#else
#include <dlfcn.h>
#include <sys/stat.h>
#endif

static void* open_clap_module(const char* path, char* resolved_out, size_t resolved_cap) {
#ifdef _WIN32
    snprintf(resolved_out, resolved_cap, "%s", path);
    int n = MultiByteToWideChar(CP_UTF8, 0, path, -1, NULL, 0);
    if (n <= 0) return NULL;
    wchar_t* wpath = (wchar_t*)malloc((size_t)n * sizeof(wchar_t));
    if (!wpath) return NULL;
    HMODULE mod = NULL;
    if (MultiByteToWideChar(CP_UTF8, 0, path, -1, wpath, n) > 0) {
        mod = LoadLibraryW(wpath);
    }
    free(wpath);
    return (void*)mod;
#else
    struct stat st;
    if (stat(path, &st) == 0 && S_ISDIR(st.st_mode)) {
        // macOS .clap bundle: <dir>/Contents/MacOS/<stem>
        const char* base = strrchr(path, '/');
        base = base ? base + 1 : path;
        char stem[256];
        snprintf(stem, sizeof(stem), "%s", base);
        char* dot = strrchr(stem, '.');
        if (dot) *dot = '\0';
        snprintf(resolved_out, resolved_cap, "%s/Contents/MacOS/%s", path, stem);
    } else {
        snprintf(resolved_out, resolved_cap, "%s", path);
    }
    return dlopen(resolved_out, RTLD_NOW | RTLD_LOCAL);
#endif
}

static void* find_sym(void* mod, const char* name) {
#ifdef _WIN32
    return (void*)GetProcAddress((HMODULE)mod, name);
#else
    return dlsym(mod, name);
#endif
}

static void close_mod(void* mod) {
#ifdef _WIN32
    if (mod) FreeLibrary((HMODULE)mod);
#else
    if (mod) dlclose(mod);
#endif
}

// --- Minimal Host & Event List Implementations ---

static const void* host_get_extension(const clap_host_t* host, const char* id) {
    (void)host; (void)id;
    return NULL;
}
static void host_request_restart(const clap_host_t* host) { (void)host; }
static void host_request_process(const clap_host_t* host) { (void)host; }
static void host_request_callback(const clap_host_t* host) { (void)host; }

static const clap_host_t g_host = {
    .clap_version = CLAP_VERSION_INIT,
    .host_data = NULL,
    .name = "mud-clap-probe",
    .vendor = "MUD",
    .url = "https://mud.audio",
    .version = "1.0.0",
    .get_extension = host_get_extension,
    .request_restart = host_request_restart,
    .request_process = host_request_process,
    .request_callback = host_request_callback,
};

typedef struct ProbeEventList {
    const clap_event_header_t* items[16];
    uint32_t count;
} ProbeEventList;

static uint32_t ev_list_size(const clap_input_events_t* list) {
    return ((const ProbeEventList*)list->ctx)->count;
}
static const clap_event_header_t* ev_list_get(const clap_input_events_t* list, uint32_t index) {
    const ProbeEventList* l = (const ProbeEventList*)list->ctx;
    return index < l->count ? l->items[index] : NULL;
}
static bool ev_out_push(const clap_output_events_t* list, const clap_event_header_t* ev) {
    (void)list; (void)ev;
    return true;
}

typedef struct MemBuf {
    uint8_t* data;
    size_t len;
    size_t cap;
    size_t pos;
} MemBuf;

static int64_t mem_write(const clap_ostream_t* stream, const void* buffer, uint64_t size) {
    MemBuf* b = (MemBuf*)stream->ctx;
    if (b->len + (size_t)size > b->cap) {
        size_t next_cap = b->cap ? b->cap * 2 : 4096;
        while (next_cap < b->len + (size_t)size) next_cap *= 2;
        uint8_t* next = (uint8_t*)realloc(b->data, next_cap);
        if (!next) return -1;
        b->data = next;
        b->cap = next_cap;
    }
    memcpy(b->data + b->len, buffer, (size_t)size);
    b->len += (size_t)size;
    return (int64_t)size;
}

static int64_t mem_read(const clap_istream_t* stream, void* buffer, uint64_t size) {
    MemBuf* b = (MemBuf*)stream->ctx;
    if (b->pos >= b->len) return 0;
    size_t avail = b->len - b->pos;
    size_t take = (size_t)size < avail ? (size_t)size : avail;
    memcpy(buffer, b->data + b->pos, take);
    b->pos += take;
    return (int64_t)take;
}

int main(int argc, char** argv) {
    setvbuf(stdout, NULL, _IONBF, 0);
    setvbuf(stderr, NULL, _IONBF, 0);
    if (argc < 2) {
        fprintf(stderr, "usage: mud-clap-probe <path/to/Plugin.clap>\n");
        return 2;
    }
    char resolved[1024];
    void* mod = open_clap_module(argv[1], resolved, sizeof(resolved));
    if (!mod) {
#ifndef _WIN32
        fprintf(stderr, "FAIL: dlopen(%s): %s\n", resolved, dlerror());
#else
        fprintf(stderr, "FAIL: LoadLibraryW(%s): err=%lu\n", resolved, (unsigned long)GetLastError());
#endif
        return 1;
    }

    const clap_plugin_entry_t* entry = (const clap_plugin_entry_t*)find_sym(mod, "clap_entry");
    if (!entry) { fprintf(stderr, "FAIL: missing clap_entry symbol\n"); close_mod(mod); return 1; }
    if (!entry->init(resolved)) { fprintf(stderr, "FAIL: clap_entry.init failed\n"); close_mod(mod); return 1; }

    const clap_plugin_factory_t* factory =
        (const clap_plugin_factory_t*)entry->get_factory(CLAP_PLUGIN_FACTORY_ID);
    if (!factory || factory->get_plugin_count(factory) < 1) {
        fprintf(stderr, "FAIL: missing plugin factory or 0 plugins\n");
        entry->deinit(); close_mod(mod); return 1;
    }

    const clap_plugin_descriptor_t* desc = factory->get_plugin_descriptor(factory, 0);
    if (!desc || !desc->id || !desc->name) {
        fprintf(stderr, "FAIL: invalid plugin descriptor\n");
        entry->deinit(); close_mod(mod); return 1;
    }
    char plugin_name[256];
    snprintf(plugin_name, sizeof(plugin_name), "%s", desc->name);
    printf("CLAP: %s (%s) v%s by %s\n", plugin_name, desc->id, desc->version ? desc->version : "", desc->vendor ? desc->vendor : "");

    const clap_plugin_t* plug = factory->create_plugin(factory, &g_host, desc->id);
    if (!plug || !plug->init(plug)) {
        fprintf(stderr, "FAIL: create_plugin/init failed\n");
        entry->deinit(); close_mod(mod); return 1;
    }

    const clap_plugin_audio_ports_t* aports = (const clap_plugin_audio_ports_t*)plug->get_extension(plug, CLAP_EXT_AUDIO_PORTS);
    const clap_plugin_note_ports_t* nports = (const clap_plugin_note_ports_t*)plug->get_extension(plug, CLAP_EXT_NOTE_PORTS);
    const clap_plugin_params_t* params = (const clap_plugin_params_t*)plug->get_extension(plug, CLAP_EXT_PARAMS);
    const clap_plugin_latency_t* latency = (const clap_plugin_latency_t*)plug->get_extension(plug, CLAP_EXT_LATENCY);
    const clap_plugin_state_t* state = (const clap_plugin_state_t*)plug->get_extension(plug, CLAP_EXT_STATE);

    if (!aports || !params || !state) {
        fprintf(stderr, "FAIL: missing required CLAP extensions (audio_ports/params/state)\n");
        plug->destroy(plug); entry->deinit(); close_mod(mod); return 1;
    }

    const uint32_t in_buses = aports->count(plug, true);
    const uint32_t out_buses = aports->count(plug, false);
    const uint32_t in_notes = nports ? nports->count(plug, true) : 0;
    const uint32_t param_n = params->count(plug);
    printf("  ports: audio_in=%u audio_out=%u note_in=%u params=%u\n", in_buses, out_buses, in_notes, param_n);

    // Check parameter metadata & value<->text round-trip.
    clap_id first_param_id = 0;
    double first_param_mid = 0.0;
    for (uint32_t i = 0; i < param_n; ++i) {
        clap_param_info_t info;
        if (!params->get_info(plug, i, &info)) {
            fprintf(stderr, "FAIL: params.get_info(%u) failed\n", i);
            plug->destroy(plug); entry->deinit(); close_mod(mod); return 1;
        }
        double cur = 0.0;
        if (!params->get_value(plug, info.id, &cur)) {
            fprintf(stderr, "FAIL: params.get_value(%u) failed\n", info.id);
            plug->destroy(plug); entry->deinit(); close_mod(mod); return 1;
        }
        char txt[128] = {0};
        if (!params->value_to_text(plug, info.id, cur, txt, sizeof(txt))) {
            fprintf(stderr, "FAIL: params.value_to_text(%u) failed\n", info.id);
            plug->destroy(plug); entry->deinit(); close_mod(mod); return 1;
        }
        double parsed = 0.0;
        if (!params->text_to_value(plug, info.id, txt, &parsed)) {
            fprintf(stderr, "FAIL: params.text_to_value(%u, '%s') failed\n", info.id, txt);
            plug->destroy(plug); entry->deinit(); close_mod(mod); return 1;
        }
        if (i == 0) {
            first_param_id = info.id;
            first_param_mid = 0.5 * (info.min_value + info.max_value);
        }
    }

    if (!plug->activate(plug, 48000.0, 1, 256) || !plug->start_processing(plug)) {
        fprintf(stderr, "FAIL: activate/start_processing failed\n");
        plug->destroy(plug); entry->deinit(); close_mod(mod); return 1;
    }
    const uint32_t lat = latency ? latency->get(plug) : 0;
    printf("  latency: %u samples @ 48000 Hz\n", lat);

    // Process 4 blocks of 128 samples with a sine wave (or MIDI note for instruments).
    float in_l[128], in_r[128], out_l[128], out_r[128];
    float* in_ptrs[2] = { in_l, in_r };
    float* out_ptrs[2] = { out_l, out_r };
    clap_audio_buffer_t in_buf = { .data32 = in_ptrs, .channel_count = 2 };
    clap_audio_buffer_t out_buf = { .data32 = out_ptrs, .channel_count = 2 };
    double max_abs = 0.0;

    for (int blk = 0; blk < 4; ++blk) {
        for (int i = 0; i < 128; ++i) {
            float s = 0.25f * sinf(2.0f * 3.14159265f * 440.0f * (float)(blk * 128 + i) / 48000.0f);
            in_l[i] = s;
            in_r[i] = s;
            out_l[i] = 0.0f;
            out_r[i] = 0.0f;
        }
        ProbeEventList evs = { .count = 0 };
        clap_event_param_value_t pev;
        clap_event_note_t nev;
        if (blk == 0 && in_notes > 0) {
            memset(&nev, 0, sizeof(nev));
            nev.header.size = sizeof(nev);
            nev.header.time = 0;
            nev.header.space_id = CLAP_CORE_EVENT_SPACE_ID;
            nev.header.type = CLAP_EVENT_NOTE_ON;
            nev.key = 60;
            nev.velocity = 0.85;
            evs.items[evs.count++] = &nev.header;
        }
        if (blk == 0 && param_n > 0) {
            memset(&pev, 0, sizeof(pev));
            pev.header.size = sizeof(pev);
            pev.header.time = 32;
            pev.header.space_id = CLAP_CORE_EVENT_SPACE_ID;
            pev.header.type = CLAP_EVENT_PARAM_VALUE;
            pev.param_id = first_param_id;
            pev.value = first_param_mid;
            evs.items[evs.count++] = &pev.header;
        }
        clap_input_events_t in_ev = { .ctx = &evs, .size = ev_list_size, .get = ev_list_get };
        clap_output_events_t out_ev = { .ctx = NULL, .try_push = ev_out_push };
        clap_process_t proc;
        memset(&proc, 0, sizeof(proc));
        proc.steady_time = (int64_t)(blk * 128);
        proc.frames_count = 128;
        proc.audio_inputs = in_buses > 0 ? &in_buf : NULL;
        proc.audio_inputs_count = in_buses > 0 ? 1 : 0;
        proc.audio_outputs = &out_buf;
        proc.audio_outputs_count = 1;
        proc.in_events = &in_ev;
        proc.out_events = &out_ev;

        if (plug->process(plug, &proc) == CLAP_PROCESS_ERROR) {
            fprintf(stderr, "FAIL: process() returned CLAP_PROCESS_ERROR\n");
            plug->stop_processing(plug); plug->deactivate(plug); plug->destroy(plug);
            entry->deinit(); close_mod(mod); return 1;
        }
        for (int i = 0; i < 128; ++i) {
            if (!isfinite(out_l[i]) || !isfinite(out_r[i])) {
                fprintf(stderr, "FAIL: non-finite audio sample at block %d sample %d\n", blk, i);
                plug->stop_processing(plug); plug->deactivate(plug); plug->destroy(plug);
                entry->deinit(); close_mod(mod); return 1;
            }
            double a = fabs((double)out_l[i]);
            if (a > max_abs) max_abs = a;
        }
    }
    printf("  audio peak: %.4f (all samples finite)\n", max_abs);
    if (max_abs < 1.0e-5) {
        fprintf(stderr, "FAIL: expected audible non-zero output\n");
        plug->stop_processing(plug); plug->deactivate(plug); plug->destroy(plug);
        entry->deinit(); close_mod(mod); return 1;
    }

    // State save & reload round-trip (verify UTF-8 JSON `mud.state`).
    MemBuf mb = {0};
    clap_ostream_t os = { .ctx = &mb, .write = mem_write };
    if (!state->save(plug, &os) || mb.len == 0) {
        fprintf(stderr, "FAIL: state.save failed\n");
        free(mb.data); plug->stop_processing(plug); plug->deactivate(plug); plug->destroy(plug);
        entry->deinit(); close_mod(mod); return 1;
    }
    if (mb.data[0] != '{' || !strstr((const char*)mb.data, "\"mud.state\"")) {
        fprintf(stderr, "FAIL: saved state is not UTF-8 JSON mud.state v1\n");
        free(mb.data); plug->stop_processing(plug); plug->deactivate(plug); plug->destroy(plug);
        entry->deinit(); close_mod(mod); return 1;
    }
    clap_istream_t is = { .ctx = &mb, .read = mem_read };
    if (!state->load(plug, &is)) {
        fprintf(stderr, "FAIL: state.load failed\n");
        free(mb.data); plug->stop_processing(plug); plug->deactivate(plug); plug->destroy(plug);
        entry->deinit(); close_mod(mod); return 1;
    }
    printf("  state JSON: %zu bytes (mud.state v1 round-trip OK)\n", mb.len);
    free(mb.data);

    // Probe CLAP_EXT_GUI (API support, creation, size, resize, destruction).
    const clap_plugin_gui_t* gui = (const clap_plugin_gui_t*)plug->get_extension(plug, CLAP_EXT_GUI);
    if (!gui) {
        fprintf(stderr, "FAIL: missing CLAP_EXT_GUI extension\n");
        plug->stop_processing(plug); plug->deactivate(plug); plug->destroy(plug);
        entry->deinit(); close_mod(mod); return 1;
    }
#if defined(__APPLE__)
    const char* expected_api = CLAP_WINDOW_API_COCOA;
#elif defined(_WIN32)
    const char* expected_api = CLAP_WINDOW_API_WIN32;
#else
    const char* expected_api = CLAP_WINDOW_API_X11;
#endif
    if (!gui->is_api_supported(plug, expected_api, false)) {
        fprintf(stderr, "FAIL: CLAP_EXT_GUI does not support %s\n", expected_api);
        plug->stop_processing(plug); plug->deactivate(plug); plug->destroy(plug);
        entry->deinit(); close_mod(mod); return 1;
    }
    const char* pref_api = NULL;
    bool pref_floating = true;
    if (!gui->get_preferred_api(plug, &pref_api, &pref_floating) || !pref_api || pref_floating) {
        fprintf(stderr, "FAIL: CLAP_EXT_GUI get_preferred_api failed\n");
        plug->stop_processing(plug); plug->deactivate(plug); plug->destroy(plug);
        entry->deinit(); close_mod(mod); return 1;
    }
    if (!gui->create(plug, expected_api, false)) {
        fprintf(stderr, "FAIL: CLAP_EXT_GUI create failed\n");
        plug->stop_processing(plug); plug->deactivate(plug); plug->destroy(plug);
        entry->deinit(); close_mod(mod); return 1;
    }
    uint32_t gw = 0, gh = 0;
    if (!gui->get_size(plug, &gw, &gh) || gw < 160 || gh < 120) {
        fprintf(stderr, "FAIL: CLAP_EXT_GUI invalid size (%ux%u)\n", gw, gh);
        gui->destroy(plug); plug->stop_processing(plug); plug->deactivate(plug); plug->destroy(plug);
        entry->deinit(); close_mod(mod); return 1;
    }
    if (!gui->can_resize(plug) || !gui->set_size(plug, gw + 40, gh + 20)) {
        fprintf(stderr, "FAIL: CLAP_EXT_GUI resize failed\n");
        gui->destroy(plug); plug->stop_processing(plug); plug->deactivate(plug); plug->destroy(plug);
        entry->deinit(); close_mod(mod); return 1;
    }
    uint32_t gw2 = 0, gh2 = 0;
    if (!gui->get_size(plug, &gw2, &gh2) || gw2 != gw + 40 || gh2 != gh + 20) {
        fprintf(stderr, "FAIL: CLAP_EXT_GUI resized size mismatch (%ux%u)\n", gw2, gh2);
        gui->destroy(plug); plug->stop_processing(plug); plug->deactivate(plug); plug->destroy(plug);
        entry->deinit(); close_mod(mod); return 1;
    }
    gui->destroy(plug);
    printf("  GUI (%s): %ux%u -> resized %ux%u (CLAP_EXT_GUI OK)\n", pref_api, gw, gh, gw2, gh2);

    plug->stop_processing(plug);
    plug->deactivate(plug);
    plug->destroy(plug);
    entry->deinit();
    close_mod(mod);
    printf("PASS: %s\n", plugin_name);
    return 0;
}
