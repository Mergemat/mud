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
    /* Optional hook invoked at the start of every render tick (e.g. Metal shaders). */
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

/* Returns X11 ConnectionNumber fd on Linux for CLAP posix-fd integration, or -1 on macOS/Windows. */
int              mud_platform_view_get_fd(const MudPlatformView* view);

/* Returns native child view handle (macOS: NSView*, Windows: HWND, Linux: (void*)(uintptr_t)Window). */
void*            mud_platform_view_get_native_handle(const MudPlatformView* view);

/* Returns the dynamically registered OS class name (for diagnostics/collision testing). */
const char*      mud_platform_view_get_class_name(const MudPlatformView* view);

#ifdef __APPLE__
/* Zero-JUCE Metal offscreen WGSL/MSL shader helper for macOS compositing into mud_ui_set_shader_frame. */
typedef struct MudMacShader MudMacShader;

MudMacShader* mud_macos_shader_create(const char* metal_source, size_t source_len);
void          mud_macos_shader_destroy(MudMacShader* shader);
/* Renders one BGRA8 premultiplied frame and pushes it into view's mud_ui_set_shader_frame(shader_index). */
int32_t       mud_macos_shader_render(
    MudMacShader*    shader,
    MudPlatformView* view,
    uint32_t         shader_index,
    uint32_t         width,
    uint32_t         height,
    float            time_sec,
    const float*     params,
    uint32_t         param_count
);
#endif

#ifdef __cplusplus
}
#endif

#endif /* MUD_PLATFORM_VIEW_H */
