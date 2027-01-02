#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

typedef struct {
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
} MudUiAnalysisHeaderC;

typedef struct {
    void* user_data;
    double   (*get_param)(void* user_data, uint32_t param_index);
    void     (*set_param_begin)(void* user_data, uint32_t param_index);
    void     (*set_param_value)(void* user_data, uint32_t param_index, double value);
    void     (*set_param_end)(void* user_data, uint32_t param_index);
    size_t   (*get_preset_catalog_json)(void* user_data, uint8_t* out_buf, size_t out_cap);
    void     (*preset_action)(void* user_data, const char* action, const char* arg);
    int32_t  (*get_analysis_snapshot)(
        void*                 user_data,
        MudUiAnalysisHeaderC* out_header,
        float*                in_bins,
        float*                out_bins,
        float*                delta_bins,
        uint32_t              max_bins,
        float*                taps,
        uint32_t              max_taps
    );
    int32_t  (*request_resize)(void* user_data, uint32_t width, uint32_t height);
} MudUiHostCallbacksC;

uint64_t mud_ui_cb_store(const uint8_t* raw_ptr) {
    if (!raw_ptr) return 0;
    MudUiHostCallbacksC* copy = (MudUiHostCallbacksC*)calloc(1, sizeof(MudUiHostCallbacksC));
    if (!copy) return 0;
    memcpy(copy, raw_ptr, sizeof(MudUiHostCallbacksC));
    return (uint64_t)(uintptr_t)copy;
}

void mud_ui_cb_free(uint64_t handle) {
    if (!handle) return;
    free((void*)(uintptr_t)handle);
}

int32_t mud_ui_cb_has_get_param(uint64_t handle) {
    if (!handle) return 0;
    const MudUiHostCallbacksC* cb = (const MudUiHostCallbacksC*)(uintptr_t)handle;
    return cb->get_param != NULL ? 1 : 0;
}

double mud_ui_cb_get_param(uint64_t handle, uint32_t param_index) {
    if (!handle) return 0.0;
    const MudUiHostCallbacksC* cb = (const MudUiHostCallbacksC*)(uintptr_t)handle;
    return cb->get_param ? cb->get_param(cb->user_data, param_index) : 0.0;
}

void mud_ui_cb_set_param_begin(uint64_t handle, uint32_t param_index) {
    if (!handle) return;
    const MudUiHostCallbacksC* cb = (const MudUiHostCallbacksC*)(uintptr_t)handle;
    if (cb->set_param_begin) cb->set_param_begin(cb->user_data, param_index);
}

void mud_ui_cb_set_param_value(uint64_t handle, uint32_t param_index, double value) {
    if (!handle) return;
    const MudUiHostCallbacksC* cb = (const MudUiHostCallbacksC*)(uintptr_t)handle;
    if (cb->set_param_value) cb->set_param_value(cb->user_data, param_index, value);
}

void mud_ui_cb_set_param_end(uint64_t handle, uint32_t param_index) {
    if (!handle) return;
    const MudUiHostCallbacksC* cb = (const MudUiHostCallbacksC*)(uintptr_t)handle;
    if (cb->set_param_end) cb->set_param_end(cb->user_data, param_index);
}

uint64_t mud_ui_cb_get_preset_catalog(uint64_t handle, uint8_t* buf, size_t len) {
    if (!handle || !buf || len == 0) return 0;
    const MudUiHostCallbacksC* cb = (const MudUiHostCallbacksC*)(uintptr_t)handle;
    if (!cb->get_preset_catalog_json) return 0;
    return (uint64_t)cb->get_preset_catalog_json(cb->user_data, buf, len);
}

void mud_ui_cb_preset_action(uint64_t handle, const uint8_t* act, size_t act_len, const uint8_t* arg, size_t arg_len) {
    if (!handle) return;
    const MudUiHostCallbacksC* cb = (const MudUiHostCallbacksC*)(uintptr_t)handle;
    if (!cb->preset_action) return;
    char act_buf[64];
    char arg_buf[512];
    size_t n1 = act_len < sizeof(act_buf) - 1 ? act_len : sizeof(act_buf) - 1;
    size_t n2 = arg_len < sizeof(arg_buf) - 1 ? arg_len : sizeof(arg_buf) - 1;
    if (act && n1 > 0) memcpy(act_buf, act, n1);
    act_buf[n1] = '\0';
    if (arg && n2 > 0) memcpy(arg_buf, arg, n2);
    arg_buf[n2] = '\0';
    cb->preset_action(cb->user_data, act_buf, arg_buf);
}

int32_t mud_ui_cb_get_analysis(
    uint64_t              handle,
    MudUiAnalysisHeaderC* out_header,
    float*                in_bins,
    size_t                in_len,
    float*                out_bins,
    size_t                out_len,
    float*                delta_bins,
    size_t                delta_len,
    float*                taps,
    size_t                taps_len
) {
    if (!handle || !out_header) return 0;
    const MudUiHostCallbacksC* cb = (const MudUiHostCallbacksC*)(uintptr_t)handle;
    if (!cb->get_analysis_snapshot) return 0;
    size_t min_bins = in_len;
    if (out_len < min_bins) min_bins = out_len;
    if (delta_len < min_bins) min_bins = delta_len;
    return cb->get_analysis_snapshot(
        cb->user_data,
        out_header,
        in_bins,
        out_bins,
        delta_bins,
        (uint32_t)min_bins,
        taps,
        (uint32_t)taps_len
    );
}

int32_t mud_ui_cb_request_resize(uint64_t handle, uint32_t width, uint32_t height) {
    if (!handle) return 0;
    const MudUiHostCallbacksC* cb = (const MudUiHostCallbacksC*)(uintptr_t)handle;
    return cb->request_resize ? cb->request_resize(cb->user_data, width, height) : 0;
}
