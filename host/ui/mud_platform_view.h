#ifndef MUD_PLATFORM_VIEW_H
#define MUD_PLATFORM_VIEW_H

#include "mud_ui.h"
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* Optional function table for calling pkg/mud_ui (NULL fields fall back to linked mud_ui_* symbols). */
typedef struct MudUiApi {
    void    (*get_size)(uint64_t handle, uint32_t* out_w, uint32_t* out_h);
    void    (*set_size)(uint64_t handle, uint32_t width, uint32_t height);
    void    (*set_scale)(uint64_t handle, double scale);
    int32_t (*mouse_event)(uint64_t handle, const MudUiMouseEvent* ev);
    int32_t (*key_event)(uint64_t handle, const MudUiKeyEvent* ev);
    int32_t (*tick_and_render)(
        uint64_t        handle,
        uint8_t*        rgba_out,
        size_t          rgba_len,
        uint32_t        width,
        uint32_t        height,
        MudUiDirtyRect* dirty_rect_out
    );
    void    (*set_shader_frame)(
        uint64_t       handle,
        uint32_t       shader_index,
        const uint8_t* pixels,
        size_t         pixels_len,
        uint32_t       width,
        uint32_t       height,
        int32_t        pixel_format
    );
} MudUiApi;

typedef struct MudPlatformViewConfig {
    /* Unique plugin identifier/UUID (used to register collision-free NSView / WNDCLASSEXW classes). */
    const char*     plugin_id;
    uint64_t        ui_handle;
    uint32_t        initial_width;
    uint32_t        initial_height;
    double          initial_scale;
    uint32_t        target_fps;
    /* Optional API table; pass NULL to bind directly to mud_ui_* symbols. */
    const MudUiApi* api;
    /* Optional hook invoked at the start of every render tick (e.g. Metal / Vulkan shaders). */
    void (*on_before_tick)(void* tick_ctx);
    void*           tick_ctx;
} MudPlatformViewConfig;

typedef struct MudPlatformView MudPlatformView;

/* Uniform platform-agnostic embedded child-view API across macOS (NSView), Windows (HWND), Linux (X11). */
MudPlatformView* mud_platform_view_create(const MudPlatformViewConfig* cfg);
void             mud_platform_view_destroy(MudPlatformView* view);

/* Attach/reparent into DAW parent handle (macOS: NSView*, Windows: HWND, Linux: X11 Window cast to void*). */
int32_t          mud_platform_view_attach(MudPlatformView* view, void* parent_handle);
void             mud_platform_view_detach(MudPlatformView* view);

void             mud_platform_view_set_size(MudPlatformView* view, uint32_t width, uint32_t height);
void             mud_platform_view_set_scale(MudPlatformView* view, double scale);
void             mud_platform_view_show(MudPlatformView* view);
void             mud_platform_view_hide(MudPlatformView* view);

/* Pump OS events (X11) and render one frame into the child view if dirty. */
void             mud_platform_view_tick(MudPlatformView* view);

/* Forward a rendered GPU shader frame into the view's pkg/mud_ui instance. */
int32_t          mud_platform_view_push_shader_frame(
    MudPlatformView* view,
    uint32_t         shader_index,
    const uint8_t*   pixels,
    size_t           pixels_len,
    uint32_t         width,
    uint32_t         height,
    int32_t          pixel_format
);

/* Returns X11 ConnectionNumber fd on Linux for CLAP posix-fd integration, or -1 on macOS/Windows. */
int              mud_platform_view_get_fd(const MudPlatformView* view);

/* Returns native child view handle (macOS: NSView*, Windows: HWND, Linux: (void*)(uintptr_t)Window). */
void*            mud_platform_view_get_native_handle(const MudPlatformView* view);

/* Returns the dynamically registered OS class name (for diagnostics/collision testing). */
const char*      mud_platform_view_get_class_name(const MudPlatformView* view);

/* --- Shared Cross-Platform WGSL Shader ABI (matches pkg/mud_view/src/wgsl.blood & mud-naga) --- */

#define MUD_SHADER_MAX_PARAMS    256u
#define MUD_SHADER_SPECTRUM_BINS 2049u
#define MUD_SHADER_MAX_CUSTOM    64u

/* Exact byte-for-byte layout of WGSL `struct MUD` (@group(0) @binding(0) var<storage, read> u: MUD;).
 * Total size: 25912 bytes (8-byte aligned).
 * Field offsets:
 *   resolution:   0    time:       8    rate:      12
 *   param_count: 16    live:      20    rms:       24
 *   peak:        28    corr:      32    mono_loss: 36
 *   peak_hz:     40    params:    44    input:   1068
 *   output:    9264    delta:  17460    custom: 25656 */
typedef struct MudShaderUniforms {
    float    resolution[2];
    float    time;
    float    rate;
    uint32_t param_count;
    uint32_t live;
    float    rms;
    float    peak;
    float    correlation;
    float    mono_loss;
    float    peak_hz;
    float    params[MUD_SHADER_MAX_PARAMS];
    float    input[MUD_SHADER_SPECTRUM_BINS];
    float    output[MUD_SHADER_SPECTRUM_BINS];
    float    delta[MUD_SHADER_SPECTRUM_BINS];
    float    custom[MUD_SHADER_MAX_CUSTOM];
} MudShaderUniforms;

#if defined(__cplusplus)
static_assert(sizeof(MudShaderUniforms) == 25912u, "MudShaderUniforms size must match WGSL struct MUD");
static_assert(offsetof(MudShaderUniforms, params) == 44u, "MudShaderUniforms.params offset mismatch");
static_assert(offsetof(MudShaderUniforms, custom) == 25656u, "MudShaderUniforms.custom offset mismatch");
#elif defined(__STDC_VERSION__) && __STDC_VERSION__ >= 201112L
_Static_assert(sizeof(MudShaderUniforms) == 25912u, "MudShaderUniforms size must match WGSL struct MUD");
_Static_assert(offsetof(MudShaderUniforms, params) == 44u, "MudShaderUniforms.params offset mismatch");
_Static_assert(offsetof(MudShaderUniforms, custom) == 25656u, "MudShaderUniforms.custom offset mismatch");
#endif

enum {
    MUD_SHADER_RES_BUFFER  = 0u, /* Persistent read/write storage buffer (e.g. @group(1) @binding(0)) */
    MUD_SHADER_RES_UNIFORM = 1u, /* Parameter/constant-driven uniform buffer */
};

enum {
    MUD_SHADER_STAGE_FRAGMENT = 1u,
    MUD_SHADER_STAGE_COMPUTE  = 2u,
};

typedef struct MudShaderUniformWord {
    uint32_t is_param;    /* 1 => float bits of u.params[param_index]; 0 => literal uint32 bits */
    uint32_t bits;        /* Literal 32-bit word when is_param == 0 */
    uint32_t param_index; /* Normalized parameter index when is_param == 1 */
} MudShaderUniformWord;

typedef struct MudShaderResourceDesc {
    uint32_t                    kind;        /* MUD_SHADER_RES_BUFFER or MUD_SHADER_RES_UNIFORM */
    uint32_t                    metal_slot;  /* Metal [[buffer(slot)]] index from editor.json gpu.resources[].slot */
    uint32_t                    vk_binding;  /* Vulkan set=0 binding index from editor.json gpu.resources[].binding */
    uint32_t                    group;       /* Original WGSL @group(g) */
    uint32_t                    original;    /* Original WGSL @binding(b) */
    uint32_t                    stages;      /* Bitmask: MUD_SHADER_STAGE_FRAGMENT | MUD_SHADER_STAGE_COMPUTE */
    uint32_t                    bytes;       /* Byte size of buffer (4-byte aligned) */
    const MudShaderUniformWord* values;      /* Optional uniform words (MUD_SHADER_RES_UNIFORM) */
    uint32_t                    value_count;
} MudShaderResourceDesc;

typedef struct MudShaderKernelDesc {
    const char*     entry_name;   /* SPIR-V compute entry point name (gpu.kernels[].entry) */
    const char*     metal_name;   /* Metal compute function name (gpu.kernels[].metal) */
    uint32_t        threads[3];   /* @workgroup_size(x, y, z) */
    uint32_t        groups[3];    /* Threadgroup dispatch counts (x, y, z) */
    const uint32_t* shared_bytes; /* Per-index Metal threadgroup memory byte sizes */
    uint32_t        shared_count;
} MudShaderKernelDesc;

typedef struct MudShaderDesc {
    const char*                  metal_source;
    size_t                       metal_source_len;
    const uint32_t*              spirv_words;
    size_t                       spirv_word_count;
    const MudShaderResourceDesc* resources;
    uint32_t                     resource_count;
    const MudShaderKernelDesc*   kernels;
    uint32_t                     kernel_count;
    const uint32_t*              sizes;      /* Runtime storage array byte sizes (Metal buffer(30)) */
    uint32_t                     size_count;
} MudShaderDesc;

#ifdef __APPLE__
/* Zero-JUCE Metal offscreen WGSL/MSL shader runner with @compute + persistent @group(1) storage buffers. */
typedef struct MudMacShader MudMacShader;

MudMacShader* mud_macos_shader_create(const MudShaderDesc* desc);
void          mud_macos_shader_destroy(MudMacShader* shader);
void          mud_macos_shader_reset(MudMacShader* shader);

/* Renders compute pass(es) + fragment pass into an offscreen BGRA8 premultiplied buffer. */
int32_t       mud_macos_shader_render_bgra(
    MudMacShader*            shader,
    uint32_t                 width,
    uint32_t                 height,
    const MudShaderUniforms* uniforms,
    uint8_t*                 out_bgra,
    size_t                   out_cap
);

/* Renders one BGRA8 premultiplied frame and pushes it into view's mud_ui_set_shader_frame(shader_index). */
int32_t       mud_macos_shader_render(
    MudMacShader*            shader,
    MudPlatformView*         view,
    uint32_t                 shader_index,
    uint32_t                 width,
    uint32_t                 height,
    const MudShaderUniforms* uniforms
);

/* Read back a persistent storage/uniform resource buffer (for diagnostics/GPU verification). */
size_t        mud_macos_shader_read_buffer(
    const MudMacShader* shader,
    uint32_t            resource_index,
    void*               out_buf,
    size_t              out_cap
);
#endif

#ifdef __cplusplus
}
#endif

#endif /* MUD_PLATFORM_VIEW_H */
