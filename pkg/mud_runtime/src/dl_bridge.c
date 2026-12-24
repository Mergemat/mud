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
static void dl_close_lib(dl_handle_t h) { if (h) FreeLibrary(h); }
#else
#include <dlfcn.h>
typedef void* dl_handle_t;
static dl_handle_t dl_open_lib(const char* p) { return dlopen(p, RTLD_NOW | RTLD_LOCAL); }
static void* dl_sym_lib(dl_handle_t h, const char* s) { return dlsym(h, s); }
static void dl_close_lib(dl_handle_t h) { if (h) dlclose(h); }
#endif

typedef uint64_t (*fn_state_len)(double);
typedef int32_t  (*fn_latency)(double);
typedef void     (*fn_reset)(double*, size_t, double);
typedef void     (*fn_set_tempo)(double*, size_t, double, int32_t);
typedef void     (*fn_set_midi)(double*, size_t, int32_t, float);
typedef int32_t  (*fn_observations)(const double*, size_t, float*, size_t);
typedef uint64_t (*fn_process)(
    double*, size_t,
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
    fn_state_len state_len;
    fn_latency latency;
    fn_reset reset;
    fn_set_tempo set_tempo;
    fn_set_midi set_midi;
    fn_observations observations;
    fn_process process;
} MudKernelLib;

uint64_t mud_dl_open(const char* path) {
    if (!path) return 0;
    dl_handle_t lib = dl_open_lib(path);
    if (!lib) return 0;
    MudKernelLib* k = (MudKernelLib*)calloc(1, sizeof(MudKernelLib));
    if (!k) { dl_close_lib(lib); return 0; }
    k->lib = lib;
    k->state_len = (fn_state_len)dl_sym_lib(lib, "mud_kernel_state_len");
    k->latency = (fn_latency)dl_sym_lib(lib, "mud_kernel_latency");
    k->reset = (fn_reset)dl_sym_lib(lib, "mud_kernel_reset");
    k->set_tempo = (fn_set_tempo)dl_sym_lib(lib, "mud_kernel_set_tempo");
    k->set_midi = (fn_set_midi)dl_sym_lib(lib, "mud_kernel_set_midi");
    k->observations = (fn_observations)dl_sym_lib(lib, "mud_kernel_observations");
    k->process = (fn_process)dl_sym_lib(lib, "mud_kernel_process");
    if (!k->state_len || !k->latency || !k->reset || !k->process) {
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

uint64_t mud_dl_state_len(uint64_t handle, double rate) {
    MudKernelLib* k = (MudKernelLib*)(uintptr_t)handle;
    return k ? k->state_len(rate) : 0;
}

int32_t mud_dl_latency(uint64_t handle, double rate) {
    MudKernelLib* k = (MudKernelLib*)(uintptr_t)handle;
    return k ? k->latency(rate) : 0;
}

void mud_dl_reset(uint64_t handle, double* st, size_t st_len, double rate) {
    MudKernelLib* k = (MudKernelLib*)(uintptr_t)handle;
    if (k && k->reset) k->reset(st, st_len, rate);
}

void mud_dl_set_tempo(uint64_t handle, double* st, size_t st_len, double bpm, int32_t valid) {
    MudKernelLib* k = (MudKernelLib*)(uintptr_t)handle;
    if (k && k->set_tempo) k->set_tempo(st, st_len, bpm, valid);
}

void mud_dl_set_midi(uint64_t handle, double* st, size_t st_len, int32_t index, float value) {
    MudKernelLib* k = (MudKernelLib*)(uintptr_t)handle;
    if (k && k->set_midi) k->set_midi(st, st_len, index, value);
}

int32_t mud_dl_observations(uint64_t handle, const double* st, size_t st_len, float* out, size_t out_len) {
    MudKernelLib* k = (MudKernelLib*)(uintptr_t)handle;
    return (k && k->observations) ? k->observations(st, st_len, out, out_len) : 0;
}

uint64_t mud_dl_process(
    uint64_t handle,
    double* st, size_t st_len,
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
    if (!k) return 0;
    return k->process(st, st_len, l, l_len, r, r_len, p, p_len, tl, tl_len, tr, tr_len, tap_index, sl, sl_len, sr, sr_len);
}
