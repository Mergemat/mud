#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>

#ifdef _WIN32
#include <windows.h>
typedef HMODULE dl_handle_t;
static dl_handle_t dl_open_lib(const char* p) {
    int n = MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, p, -1, NULL, 0);
    if (!n) return NULL;
    wchar_t* path = malloc((size_t)n * sizeof(*path));
    if (!path) return NULL;
    HMODULE lib = MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, p, -1, path, n)
        ? LoadLibraryW(path) : NULL;
    free(path);
    return lib;
}
static void* dl_sym_lib(dl_handle_t h, const char* s) { return (void*)GetProcAddress(h, s); }
/* Blood cdylib DLLs register runtime/TLS/exception handlers on Windows that run
   at process teardown; keep loaded Blood DLLs mapped until process exit. */
static void dl_close_lib(dl_handle_t h) { (void)h; }
#else
#include <dlfcn.h>
typedef void* dl_handle_t;
static dl_handle_t dl_open_lib(const char* p) { return dlopen(p, RTLD_NOW | RTLD_LOCAL); }
static void* dl_sym_lib(dl_handle_t h, const char* s) { return dlsym(h, s); }
static void dl_close_lib(dl_handle_t h) { if (h) dlclose(h); }
#endif

typedef uint64_t (*fn_describe)(uint8_t*, size_t);
typedef uint64_t (*fn_view)(uint8_t*, size_t);
typedef int32_t  (*fn_latency)(double);
typedef int32_t  (*fn_max_latency)(double);
typedef int32_t  (*fn_current_latency)(uint64_t);
typedef uint64_t (*fn_create)(double);
typedef void     (*fn_destroy)(uint64_t);
typedef void     (*fn_reset)(uint64_t, double);
typedef void     (*fn_set_offline)(uint64_t, int32_t);
typedef void     (*fn_set_tempo)(uint64_t, double, int32_t, double);
typedef void     (*fn_set_midi)(uint64_t, int32_t, float);
typedef float    (*fn_note_level)(uint64_t, int32_t);
typedef int32_t  (*fn_observations)(uint64_t, float*, size_t);
typedef int32_t  (*fn_midi_out)(uint64_t, uint64_t*, size_t);
typedef void     (*fn_reset_midi_out)(uint64_t);
typedef uint64_t (*fn_process)(
    uint64_t,
    float*, size_t,
    float*, size_t,
    const float*, size_t,
    float*, size_t,
    float*, size_t,
    int32_t,
    const float*, size_t,
    const float*, size_t
);

typedef struct {
    dl_handle_t lib;
    fn_describe describe;
    fn_view view;
    fn_latency latency;
    fn_max_latency max_latency;
    fn_current_latency current_latency;
    fn_create create;
    fn_destroy destroy;
    fn_reset reset;
    fn_set_offline set_offline;
    fn_set_tempo set_tempo;
    fn_set_midi set_midi;
    fn_note_level note_level;
    fn_observations observations;
    fn_midi_out midi_out;
    fn_reset_midi_out reset_midi_out;
    fn_process process;
} MudKernelLib;

uint64_t mud_dl_open(const char* path) {
    if (!path) return 0;
    dl_handle_t lib = dl_open_lib(path);
    if (!lib) return 0;
    MudKernelLib* k = (MudKernelLib*)calloc(1, sizeof(MudKernelLib));
    if (!k) { dl_close_lib(lib); return 0; }
    k->lib = lib;
    k->describe = (fn_describe)dl_sym_lib(lib, "mud_kernel_describe");
    k->view = (fn_view)dl_sym_lib(lib, "mud_kernel_view");
    k->latency = (fn_latency)dl_sym_lib(lib, "mud_kernel_latency");
    k->max_latency = (fn_max_latency)dl_sym_lib(lib, "mud_kernel_max_latency");
    k->current_latency = (fn_current_latency)dl_sym_lib(lib, "mud_kernel_current_latency");
    k->create = (fn_create)dl_sym_lib(lib, "mud_kernel_create");
    k->destroy = (fn_destroy)dl_sym_lib(lib, "mud_kernel_destroy");
    k->reset = (fn_reset)dl_sym_lib(lib, "mud_kernel_reset");
    k->set_offline = (fn_set_offline)dl_sym_lib(lib, "mud_kernel_set_offline");
    k->set_tempo = (fn_set_tempo)dl_sym_lib(lib, "mud_kernel_set_tempo");
    k->set_midi = (fn_set_midi)dl_sym_lib(lib, "mud_kernel_set_midi");
    k->note_level = (fn_note_level)dl_sym_lib(lib, "mud_kernel_note_level");
    k->observations = (fn_observations)dl_sym_lib(lib, "mud_kernel_observations");
    k->midi_out = (fn_midi_out)dl_sym_lib(lib, "mud_kernel_midi_out");
    k->reset_midi_out = (fn_reset_midi_out)dl_sym_lib(lib, "mud_kernel_reset_midi_out");
    k->process = (fn_process)dl_sym_lib(lib, "mud_kernel_process");
    if (!k->describe || !k->latency || !k->create || !k->destroy || !k->reset || !k->process) {
        dl_close_lib(lib);
        free(k);
        return 0;
    }
    return (uint64_t)(uintptr_t)k;
}

void mud_dl_close(uint64_t handle) {
    if (!handle) return;
    MudKernelLib* k = (MudKernelLib*)(uintptr_t)handle;
    dl_close_lib(k->lib);
    free(k);
}

uint64_t mud_dl_describe(uint64_t handle, uint8_t* buf, size_t len) {
    MudKernelLib* k = (MudKernelLib*)(uintptr_t)handle;
    return (k && k->describe) ? k->describe(buf, len) : 0;
}

uint64_t mud_dl_view(uint64_t handle, uint8_t* buf, size_t len) {
    MudKernelLib* k = (MudKernelLib*)(uintptr_t)handle;
    return (k && k->view) ? k->view(buf, len) : 0;
}

int32_t mud_dl_latency(uint64_t handle, double rate) {
    MudKernelLib* k = (MudKernelLib*)(uintptr_t)handle;
    return (k && k->latency) ? k->latency(rate) : 0;
}

int32_t mud_dl_max_latency(uint64_t handle, double rate) {
    MudKernelLib* k = (MudKernelLib*)(uintptr_t)handle;
    if (!k) return 0;
    if (k->max_latency) return k->max_latency(rate);
    return k->latency ? k->latency(rate) : 0;
}

int32_t mud_dl_current_latency(uint64_t handle, uint64_t inst) {
    MudKernelLib* k = (MudKernelLib*)(uintptr_t)handle;
    return (k && k->current_latency && inst) ? k->current_latency(inst) : -1;
}

uint64_t mud_dl_create(uint64_t handle, double rate) {
    MudKernelLib* k = (MudKernelLib*)(uintptr_t)handle;
    return (k && k->create) ? k->create(rate) : 0;
}

void mud_dl_destroy(uint64_t handle, uint64_t inst) {
    MudKernelLib* k = (MudKernelLib*)(uintptr_t)handle;
    if (k && k->destroy && inst) k->destroy(inst);
}

void mud_dl_reset(uint64_t handle, uint64_t inst, double rate) {
    MudKernelLib* k = (MudKernelLib*)(uintptr_t)handle;
    if (k && k->reset && inst) k->reset(inst, rate);
}

void mud_dl_set_offline(uint64_t handle, uint64_t inst, int32_t offline) {
    MudKernelLib* k = (MudKernelLib*)(uintptr_t)handle;
    if (k && k->set_offline && inst) k->set_offline(inst, offline);
}

void mud_dl_set_tempo(uint64_t handle, uint64_t inst, double bpm, int32_t valid, double ppq) {
    MudKernelLib* k = (MudKernelLib*)(uintptr_t)handle;
    if (k && k->set_tempo && inst) k->set_tempo(inst, bpm, valid, ppq);
}

void mud_dl_set_midi(uint64_t handle, uint64_t inst, int32_t index, float value) {
    MudKernelLib* k = (MudKernelLib*)(uintptr_t)handle;
    if (k && k->set_midi && inst) k->set_midi(inst, index, value);
}

float mud_dl_note_level(uint64_t handle, uint64_t inst, int32_t key) {
    MudKernelLib* k = (MudKernelLib*)(uintptr_t)handle;
    return (k && k->note_level && inst) ? k->note_level(inst, key) : 0.0f;
}

int32_t mud_dl_observations(uint64_t handle, uint64_t inst, float* out, size_t out_len) {
    MudKernelLib* k = (MudKernelLib*)(uintptr_t)handle;
    return (k && k->observations && inst) ? k->observations(inst, out, out_len) : 0;
}

int32_t mud_dl_midi_out(uint64_t handle, uint64_t inst, uint64_t* out, size_t out_len) {
    MudKernelLib* k = (MudKernelLib*)(uintptr_t)handle;
    return (k && k->midi_out && inst) ? k->midi_out(inst, out, out_len) : 0;
}

void mud_dl_reset_midi_out(uint64_t handle, uint64_t inst) {
    MudKernelLib* k = (MudKernelLib*)(uintptr_t)handle;
    if (k && k->reset_midi_out && inst) k->reset_midi_out(inst);
}

uint64_t mud_dl_process(
    uint64_t handle,
    uint64_t inst,
    float* l, size_t l_len,
    float* r, size_t r_len,
    const float* p, size_t p_len,
    float* tl, size_t tl_len,
    float* tr, size_t tr_len,
    int32_t tap_index,
    const float* sl, size_t sl_len,
    const float* sr, size_t sr_len
) {
    MudKernelLib* k = (MudKernelLib*)(uintptr_t)handle;
    if (!k || !k->process || !inst) return 0;
    return k->process(inst, l, l_len, r, r_len, p, p_len, tl, tl_len, tr, tr_len, tap_index, sl, sl_len, sr, sr_len);
}
