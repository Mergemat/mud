#pragma once

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

// Must match `@repr(C)` structs in `pkg/mud_plugin/src/clap_abi.blood`.

typedef struct MudClapAudioPortInfo {
    uint32_t id;
    uint32_t flags;
    uint32_t channel_count;
    uint32_t port_type;
    uint32_t in_place_pair;
    char name[256];
} MudClapAudioPortInfo;

typedef struct MudClapNotePortInfo {
    uint32_t id;
    uint32_t supported_dialects;
    uint32_t preferred_dialect;
    char name[256];
} MudClapNotePortInfo;

typedef struct MudClapParamInfo {
    uint32_t id;
    uint32_t flags;
    double min_value;
    double max_value;
    double default_value;
    char name[256];
    char module[1024];
} MudClapParamInfo;

typedef struct MudClapEvent {
    uint32_t time;
    uint32_t kind;
    uint32_t param_id;
    uint32_t flags;
    double value;
    int16_t key;
    int16_t channel;
    int16_t port_index;
    int16_t reserved;
    uint8_t midi_data[4];
} MudClapEvent;

typedef struct MudClapTransport {
    uint8_t valid;
    uint8_t playing;
    uint8_t is_offline;
    uint8_t reserved;
    double tempo;
    double song_pos_beats;
} MudClapTransport;

typedef struct MudClapAnalysisOut {
    int32_t live;
    int32_t has_in_corr;
    int32_t in_mono_null;
    int32_t has_out_corr;
    int32_t out_mono_null;
    uint32_t tap_count;
    uint32_t wave_count;
    double sample_rate;
    float in_rms;
    float in_rms_l;
    float in_rms_r;
    float in_peak;
    float in_peak_l;
    float in_peak_r;
    float in_corr;
    float in_mono_loss;
    float in_peak_hz;
    float out_rms;
    float out_rms_l;
    float out_rms_r;
    float out_peak;
    float out_peak_l;
    float out_peak_r;
    float out_corr;
    float out_mono_loss;
    float out_peak_hz;
    float taps[64];
    float wave_l[128];
    float wave_r[128];
} MudClapAnalysisOut;

enum {
    MUD_CLAP_EVENT_NOTE_ON = 0,
    MUD_CLAP_EVENT_NOTE_OFF = 1,
    MUD_CLAP_EVENT_NOTE_CHOKE = 2,
    MUD_CLAP_EVENT_NOTE_END = 3,
    MUD_CLAP_EVENT_PARAM_VALUE = 5,
    MUD_CLAP_EVENT_PARAM_MOD = 6,
    MUD_CLAP_EVENT_MIDI = 10,
};

enum {
    MUD_CLAP_PORT_TYPE_MONO = 1,
    MUD_CLAP_PORT_TYPE_STEREO = 2,
};

// Direct symbols exported by the Blood staticlib (macOS/Linux) or dynamically
// resolved & pinned from the sibling Blood cdylib DLL on Windows.
#ifndef MUD_KERNEL_DLL
uint64_t mud_clap_create(const uint8_t* presets_ptr, size_t presets_len);
void     mud_clap_destroy(uint64_t handle);
uint32_t mud_clap_init(uint64_t handle);
uint32_t mud_clap_activate(uint64_t handle, double sample_rate, uint32_t min_frames, uint32_t max_frames);
void     mud_clap_deactivate(uint64_t handle);
uint32_t mud_clap_start_processing(uint64_t handle);
void     mud_clap_stop_processing(uint64_t handle);
void     mud_clap_reset(uint64_t handle);
int32_t  mud_clap_process(
    uint64_t handle,
    float* left_ptr, size_t left_len,
    float* right_ptr, size_t right_len,
    const float* side_l_ptr, size_t side_l_len,
    const float* side_r_ptr, size_t side_r_len,
    const MudClapTransport* transport,
    const MudClapEvent* in_events_ptr, size_t in_events_len,
    MudClapEvent* out_events_ptr, size_t out_events_len,
    uint32_t* out_event_count
);
uint32_t mud_clap_audio_ports_count(uint64_t handle, uint32_t is_input);
uint32_t mud_clap_audio_ports_get(uint64_t handle, uint32_t index, uint32_t is_input, MudClapAudioPortInfo* out_info);
uint32_t mud_clap_note_ports_count(uint64_t handle, uint32_t is_input);
uint32_t mud_clap_note_ports_get(uint64_t handle, uint32_t index, uint32_t is_input, MudClapNotePortInfo* out_info);
uint32_t mud_clap_params_count(uint64_t handle);
uint32_t mud_clap_params_get_info(uint64_t handle, uint32_t index, MudClapParamInfo* out_info);
uint32_t mud_clap_params_get_value(uint64_t handle, uint32_t param_id, double* out_val);
uint32_t mud_clap_params_value_to_text(uint64_t handle, uint32_t param_id, double value, uint8_t* out_ptr, size_t out_len);
uint32_t mud_clap_params_text_to_value(uint64_t handle, uint32_t param_id, const uint8_t* txt_ptr, size_t txt_len, double* out_val);
void     mud_clap_params_flush(uint64_t handle, const MudClapEvent* ev_ptr, size_t ev_len);
uint32_t mud_clap_latency_get(uint64_t handle);
uint32_t mud_clap_take_latency_changed(uint64_t handle);
uint32_t mud_clap_tail_get(uint64_t handle);
uint64_t mud_clap_state_save(uint64_t handle, uint8_t* out_ptr, size_t out_len);
uint32_t mud_clap_state_load(uint64_t handle, const uint8_t* data_ptr, size_t data_len);
uint32_t mud_clap_preset_load(uint64_t handle, uint32_t location_kind, const uint8_t* loc_ptr, size_t loc_len, const uint8_t* key_ptr, size_t key_len);
uint64_t mud_clap_presets_discovery_json(uint64_t handle, uint8_t* out_ptr, size_t out_len);
uint64_t mud_clap_params_json(uint8_t* out_ptr, size_t out_len);
uint32_t mud_clap_param_get_plain(uint64_t handle, uint32_t param_idx, double* out_val);
uint32_t mud_clap_param_set_plain(uint64_t handle, uint32_t param_idx, double value, double* out_clap_val);
uint64_t mud_clap_preset_catalog_json(uint64_t handle, uint8_t* out_ptr, size_t out_len);
int32_t  mud_clap_preset_action(uint64_t handle, const uint8_t* act_ptr, size_t act_len, const uint8_t* arg_ptr, size_t arg_len, uint8_t* out_ptr, size_t out_len, uint64_t* out_written);
uint32_t mud_clap_analysis_pop(uint64_t handle, MudClapAnalysisOut* out_snap);
uint32_t mud_clap_telemetry_read(uint64_t handle, float* out_ptr, size_t out_len);
#endif

// Entry point symbols linked by `mud_clap_entry.cpp`.
bool mud_clap_entry_init(const char* plugin_path);
void mud_clap_entry_deinit(void);
const void* mud_clap_entry_get_factory(const char* factory_id);

#ifdef __cplusplus
}
#endif
