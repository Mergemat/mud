#ifndef MUD_VULKAN_SHADER_H
#define MUD_VULKAN_SHADER_H

#include "mud_platform_view.h"
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* Zero-SDK dynamically loaded Vulkan 1.1 offscreen WGSL/SPIR-V shader runner
 * for Windows (vulkan-1.dll via LoadLibraryA) and Linux (libvulkan.so.1 via dlopen).
 * Gracefully disables GPU shader layers if no Vulkan 1.1 driver/ICD is available. */
typedef struct MudVkShader MudVkShader;

/* Returns 1 if a Vulkan 1.1 driver and graphics+compute device are available, 0 otherwise. */
int32_t mud_vk_is_available(void);

/* Create a shader runner from SPIR-V words and resource/kernel metadata emitted by mud-naga.
 * Returns NULL cleanly if Vulkan is unavailable or pipeline creation fails. */
MudVkShader* mud_vk_shader_create(const MudShaderDesc* desc);

/* Destroy shader pipelines, buffers, and offscreen render target. */
void mud_vk_shader_destroy(MudVkShader* shader);

/* Mark all persistent storage buffers to be zero-cleared on the next render pass. */
void mud_vk_shader_reset(MudVkShader* shader);

/* Execute compute pass(es) + fragment pass and read back premultiplied RGBA8 pixels. */
int32_t mud_vk_shader_render_rgba(
    MudVkShader*             shader,
    uint32_t                 width,
    uint32_t                 height,
    const MudShaderUniforms* uniforms,
    uint8_t*                 out_rgba,
    size_t                   out_cap
);

/* Execute compute + fragment passes and forward premultiplied RGBA8 pixels into view's mud_ui. */
int32_t mud_vk_shader_render_to_view(
    MudVkShader*             shader,
    MudPlatformView*         view,
    uint32_t                 shader_index,
    uint32_t                 width,
    uint32_t                 height,
    const MudShaderUniforms* uniforms
);

#ifdef __cplusplus
}
#endif

#endif /* MUD_VULKAN_SHADER_H */
