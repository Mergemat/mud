/* Zero-SDK-bloat dynamically loaded Vulkan 1.1 WGSL/SPIR-V offscreen shader runner.
 * - Contains minimal self-contained Vulkan 1.0/1.1 C ABI typedefs and constants
 *   (ZERO external Vulkan SDK headers and ZERO -lvulkan link dependency).
 * - Dynamically loads vulkan-1.dll (LoadLibraryA) on Windows and libvulkan.so.1 (dlopen)
 *   on Linux/POSIX. Gracefully returns NULL / disables GPU shader layers if no driver is present.
 * - Supports @compute passes, persistent @group(1) storage buffers, parameter-driven uniform
 *   buffers, full 25,912-byte MUD storage uniform buffer (u.params[] + u.custom[64]),
 *   offscreen RGBA8_UNORM fragment rendering, and host readback into mud_ui_set_shader_frame. */

#include "vulkan_shader.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#ifdef _WIN32
#ifndef WIN32_LEAN_AND_MEAN
#define WIN32_LEAN_AND_MEAN
#endif
#include <windows.h>
#define MUD_VKAPI_PTR __stdcall
#else
#include <dlfcn.h>
#include <pthread.h>
#define MUD_VKAPI_PTR
#endif

/* --- Minimal Self-Contained Vulkan 1.0 / 1.1 C ABI Definitions --- */

typedef uint32_t VkFlags;
typedef uint32_t VkBool32;
typedef uint64_t VkDeviceSize;
typedef int32_t  VkResult;
typedef uint32_t VkStructureType;
typedef uint32_t VkFormat;
typedef uint32_t VkImageType;
typedef uint32_t VkImageViewType;
typedef uint32_t VkImageTiling;
typedef uint32_t VkSharingMode;
typedef uint32_t VkImageLayout;
typedef uint32_t VkAttachmentLoadOp;
typedef uint32_t VkAttachmentStoreOp;
typedef uint32_t VkPipelineBindPoint;
typedef uint32_t VkDescriptorType;
typedef uint32_t VkPrimitiveTopology;
typedef uint32_t VkPolygonMode;
typedef uint32_t VkFrontFace;
typedef uint32_t VkDynamicState;
typedef uint32_t VkCommandBufferLevel;
typedef uint32_t VkLogicOp;
typedef uint32_t VkBlendFactor;
typedef uint32_t VkBlendOp;
typedef uint32_t VkComponentSwizzle;

typedef struct VkInstance_T*       VkInstance;
typedef struct VkPhysicalDevice_T* VkPhysicalDevice;
typedef struct VkDevice_T*         VkDevice;
typedef struct VkQueue_T*          VkQueue;
typedef struct VkCommandBuffer_T*  VkCommandBuffer;

/* Non-dispatchable handles are always 64-bit unsigned integers across 32/64-bit ABIs. */
typedef uint64_t VkBuffer;
typedef uint64_t VkImage;
typedef uint64_t VkImageView;
typedef uint64_t VkDeviceMemory;
typedef uint64_t VkShaderModule;
typedef uint64_t VkDescriptorSetLayout;
typedef uint64_t VkDescriptorPool;
typedef uint64_t VkDescriptorSet;
typedef uint64_t VkPipelineLayout;
typedef uint64_t VkPipelineCache;
typedef uint64_t VkPipeline;
typedef uint64_t VkRenderPass;
typedef uint64_t VkFramebuffer;
typedef uint64_t VkCommandPool;
typedef uint64_t VkFence;
typedef uint64_t VkSemaphore;
typedef uint64_t VkSampler;
typedef uint64_t VkBufferView;

#define MUD_VK_NULL_ND ((uint64_t)0)
#define MUD_VK_TRUE    1u
#define MUD_VK_FALSE   0u
#define MUD_VK_SUCCESS 0

#define MUD_VK_MAKE_VERSION(maj, min, patch) \
    ((((uint32_t)(maj)) << 22) | (((uint32_t)(min)) << 12) | ((uint32_t)(patch)))

#define MUD_VK_SUBPASS_EXTERNAL     (~0u)
#define MUD_VK_QUEUE_FAMILY_IGNORED (~0u)
#define MUD_VK_WHOLE_SIZE           (~0ull)

/* VkStructureType */
enum {
    MUD_VK_STYPE_APPLICATION_INFO                         = 0,
    MUD_VK_STYPE_INSTANCE_CREATE_INFO                     = 1,
    MUD_VK_STYPE_DEVICE_QUEUE_CREATE_INFO                 = 2,
    MUD_VK_STYPE_DEVICE_CREATE_INFO                       = 3,
    MUD_VK_STYPE_SUBMIT_INFO                              = 4,
    MUD_VK_STYPE_MEMORY_ALLOCATE_INFO                     = 5,
    MUD_VK_STYPE_MAPPED_MEMORY_RANGE                      = 6,
    MUD_VK_STYPE_FENCE_CREATE_INFO                        = 8,
    MUD_VK_STYPE_BUFFER_CREATE_INFO                       = 12,
    MUD_VK_STYPE_IMAGE_CREATE_INFO                        = 14,
    MUD_VK_STYPE_IMAGE_VIEW_CREATE_INFO                   = 15,
    MUD_VK_STYPE_SHADER_MODULE_CREATE_INFO                = 16,
    MUD_VK_STYPE_PIPELINE_SHADER_STAGE_CREATE_INFO        = 18,
    MUD_VK_STYPE_PIPELINE_VERTEX_INPUT_STATE_CREATE_INFO  = 19,
    MUD_VK_STYPE_PIPELINE_INPUT_ASSEMBLY_STATE_CREATE_INFO= 20,
    MUD_VK_STYPE_PIPELINE_VIEWPORT_STATE_CREATE_INFO      = 22,
    MUD_VK_STYPE_PIPELINE_RASTERIZATION_STATE_CREATE_INFO = 23,
    MUD_VK_STYPE_PIPELINE_MULTISAMPLE_STATE_CREATE_INFO   = 24,
    MUD_VK_STYPE_PIPELINE_COLOR_BLEND_STATE_CREATE_INFO   = 26,
    MUD_VK_STYPE_PIPELINE_DYNAMIC_STATE_CREATE_INFO       = 27,
    MUD_VK_STYPE_GRAPHICS_PIPELINE_CREATE_INFO            = 28,
    MUD_VK_STYPE_COMPUTE_PIPELINE_CREATE_INFO             = 29,
    MUD_VK_STYPE_PIPELINE_LAYOUT_CREATE_INFO              = 30,
    MUD_VK_STYPE_DESCRIPTOR_SET_LAYOUT_CREATE_INFO        = 32,
    MUD_VK_STYPE_DESCRIPTOR_POOL_CREATE_INFO              = 33,
    MUD_VK_STYPE_DESCRIPTOR_SET_ALLOCATE_INFO             = 34,
    MUD_VK_STYPE_WRITE_DESCRIPTOR_SET                     = 35,
    MUD_VK_STYPE_FRAMEBUFFER_CREATE_INFO                  = 37,
    MUD_VK_STYPE_RENDER_PASS_CREATE_INFO                  = 38,
    MUD_VK_STYPE_COMMAND_POOL_CREATE_INFO                 = 39,
    MUD_VK_STYPE_COMMAND_BUFFER_ALLOCATE_INFO             = 40,
    MUD_VK_STYPE_COMMAND_BUFFER_BEGIN_INFO                = 42,
    MUD_VK_STYPE_RENDER_PASS_BEGIN_INFO                   = 43,
    MUD_VK_STYPE_MEMORY_BARRIER                           = 46,
};

/* Constants */
enum {
    MUD_VK_QUEUE_GRAPHICS_BIT = 0x00000001u,
    MUD_VK_QUEUE_COMPUTE_BIT  = 0x00000002u,

    MUD_VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT  = 0x00000001u,
    MUD_VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT  = 0x00000002u,
    MUD_VK_MEMORY_PROPERTY_HOST_COHERENT_BIT = 0x00000004u,
    MUD_VK_MEMORY_PROPERTY_HOST_CACHED_BIT   = 0x00000008u,

    MUD_VK_BUFFER_USAGE_TRANSFER_SRC_BIT   = 0x00000001u,
    MUD_VK_BUFFER_USAGE_TRANSFER_DST_BIT   = 0x00000002u,
    MUD_VK_BUFFER_USAGE_UNIFORM_BUFFER_BIT = 0x00000010u,
    MUD_VK_BUFFER_USAGE_STORAGE_BUFFER_BIT = 0x00000020u,

    MUD_VK_IMAGE_TYPE_2D                = 1u,
    MUD_VK_IMAGE_VIEW_TYPE_2D           = 1u,
    MUD_VK_FORMAT_R8G8B8A8_UNORM        = 37u,
    MUD_VK_IMAGE_TILING_OPTIMAL         = 0u,
    MUD_VK_SHARING_MODE_EXCLUSIVE       = 0u,
    MUD_VK_SAMPLE_COUNT_1_BIT           = 0x00000001u,
    MUD_VK_IMAGE_USAGE_TRANSFER_SRC_BIT = 0x00000001u,
    MUD_VK_IMAGE_USAGE_COLOR_ATTACH_BIT = 0x00000010u,
    MUD_VK_IMAGE_ASPECT_COLOR_BIT       = 0x00000001u,

    MUD_VK_IMAGE_LAYOUT_UNDEFINED                = 0u,
    MUD_VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL = 2u,
    MUD_VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL     = 6u,

    MUD_VK_ATTACHMENT_LOAD_OP_CLEAR      = 1u,
    MUD_VK_ATTACHMENT_LOAD_OP_DONT_CARE  = 2u,
    MUD_VK_ATTACHMENT_STORE_OP_STORE     = 0u,
    MUD_VK_ATTACHMENT_STORE_OP_DONT_CARE = 1u,

    MUD_VK_PIPELINE_BIND_POINT_GRAPHICS = 0u,
    MUD_VK_PIPELINE_BIND_POINT_COMPUTE  = 1u,

    MUD_VK_DESCRIPTOR_TYPE_UNIFORM_BUFFER = 6u,
    MUD_VK_DESCRIPTOR_TYPE_STORAGE_BUFFER = 7u,

    MUD_VK_SHADER_STAGE_VERTEX_BIT   = 0x00000001u,
    MUD_VK_SHADER_STAGE_FRAGMENT_BIT = 0x00000010u,
    MUD_VK_SHADER_STAGE_COMPUTE_BIT  = 0x00000020u,

    MUD_VK_PRIMITIVE_TOPOLOGY_TRIANGLE_LIST = 3u,
    MUD_VK_POLYGON_MODE_FILL                = 0u,
    MUD_VK_CULL_MODE_NONE                   = 0u,
    MUD_VK_FRONT_FACE_COUNTER_CLOCKWISE     = 0u,
    MUD_VK_COLOR_COMPONENT_RGBA             = 0x0000000Fu,

    MUD_VK_DYNAMIC_STATE_VIEWPORT = 0u,
    MUD_VK_DYNAMIC_STATE_SCISSOR  = 1u,

    MUD_VK_COMMAND_POOL_CREATE_RESET_BIT  = 0x00000002u,
    MUD_VK_COMMAND_BUFFER_LEVEL_PRIMARY   = 0u,
    MUD_VK_COMMAND_BUFFER_USAGE_ONE_TIME  = 0x00000001u,

    MUD_VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT         = 0x00000080u,
    MUD_VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT = 0x00000400u,
    MUD_VK_PIPELINE_STAGE_COMPUTE_SHADER_BIT          = 0x00000800u,
    MUD_VK_PIPELINE_STAGE_TRANSFER_BIT                = 0x00001000u,
    MUD_VK_PIPELINE_STAGE_HOST_BIT                    = 0x00004000u,

    MUD_VK_ACCESS_UNIFORM_READ_BIT           = 0x00000008u,
    MUD_VK_ACCESS_SHADER_READ_BIT            = 0x00000020u,
    MUD_VK_ACCESS_SHADER_WRITE_BIT           = 0x00000040u,
    MUD_VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT = 0x00000100u,
    MUD_VK_ACCESS_TRANSFER_READ_BIT          = 0x00000800u,
    MUD_VK_ACCESS_TRANSFER_WRITE_BIT         = 0x00001000u,
    MUD_VK_ACCESS_HOST_READ_BIT              = 0x00002000u,
    MUD_VK_ACCESS_HOST_WRITE_BIT             = 0x00004000u,
};

typedef struct VkExtent2D { uint32_t width; uint32_t height; } VkExtent2D;
typedef struct VkExtent3D { uint32_t width; uint32_t height; uint32_t depth; } VkExtent3D;
typedef struct VkOffset2D { int32_t x; int32_t y; } VkOffset2D;
typedef struct VkOffset3D { int32_t x; int32_t y; int32_t z; } VkOffset3D;
typedef struct VkRect2D   { VkOffset2D offset; VkExtent2D extent; } VkRect2D;

typedef struct VkApplicationInfo {
    VkStructureType sType;
    const void*     pNext;
    const char*     pApplicationName;
    uint32_t        applicationVersion;
    const char*     pEngineName;
    uint32_t        engineVersion;
    uint32_t        apiVersion;
} VkApplicationInfo;

typedef struct VkInstanceCreateInfo {
    VkStructureType          sType;
    const void*              pNext;
    VkFlags                  flags;
    const VkApplicationInfo* pApplicationInfo;
    uint32_t                 enabledLayerCount;
    const char* const*       ppEnabledLayerNames;
    uint32_t                 enabledExtensionCount;
    const char* const*       ppEnabledExtensionNames;
} VkInstanceCreateInfo;

typedef struct VkQueueFamilyProperties {
    VkFlags    queueFlags;
    uint32_t   queueCount;
    uint32_t   timestampValidBits;
    VkExtent3D minImageTransferGranularity;
} VkQueueFamilyProperties;

typedef struct VkMemoryType {
    VkFlags  propertyFlags;
    uint32_t heapIndex;
} VkMemoryType;

typedef struct VkMemoryHeap {
    VkDeviceSize size;
    VkFlags      flags;
} VkMemoryHeap;

typedef struct VkPhysicalDeviceMemoryProperties {
    uint32_t     memoryTypeCount;
    VkMemoryType memoryTypes[32];
    uint32_t     memoryHeapCount;
    VkMemoryHeap memoryHeaps[16];
} VkPhysicalDeviceMemoryProperties;

/* Prefix of VkPhysicalDeviceProperties with ample tail padding (>= 824 bytes in Vulkan 1.1). */
typedef struct VkPhysicalDevicePropertiesRaw {
    uint32_t apiVersion;
    uint32_t driverVersion;
    uint32_t vendorID;
    uint32_t deviceID;
    uint32_t deviceType;
    char     deviceName[256];
    uint8_t  padding[1024];
} VkPhysicalDevicePropertiesRaw;

typedef struct VkDeviceQueueCreateInfo {
    VkStructureType sType;
    const void*     pNext;
    VkFlags         flags;
    uint32_t        queueFamilyIndex;
    uint32_t        queueCount;
    const float*    pQueuePriorities;
} VkDeviceQueueCreateInfo;

typedef struct VkDeviceCreateInfo {
    VkStructureType                sType;
    const void*                    pNext;
    VkFlags                        flags;
    uint32_t                       queueCreateInfoCount;
    const VkDeviceQueueCreateInfo* pQueueCreateInfos;
    uint32_t                       enabledLayerCount;
    const char* const*             ppEnabledLayerNames;
    uint32_t                       enabledExtensionCount;
    const char* const*             ppEnabledExtensionNames;
    const void*                    pEnabledFeatures;
} VkDeviceCreateInfo;

typedef struct VkMemoryRequirements {
    VkDeviceSize size;
    VkDeviceSize alignment;
    uint32_t     memoryTypeBits;
} VkMemoryRequirements;

typedef struct VkMemoryAllocateInfo {
    VkStructureType sType;
    const void*     pNext;
    VkDeviceSize    allocationSize;
    uint32_t        memoryTypeIndex;
} VkMemoryAllocateInfo;

typedef struct VkMappedMemoryRange {
    VkStructureType sType;
    const void*     pNext;
    VkDeviceMemory  memory;
    VkDeviceSize    offset;
    VkDeviceSize    size;
} VkMappedMemoryRange;

typedef struct VkBufferCreateInfo {
    VkStructureType sType;
    const void*     pNext;
    VkFlags         flags;
    VkDeviceSize    size;
    VkFlags         usage;
    VkSharingMode   sharingMode;
    uint32_t        queueFamilyIndexCount;
    const uint32_t* pQueueFamilyIndices;
} VkBufferCreateInfo;

typedef struct VkImageCreateInfo {
    VkStructureType sType;
    const void*     pNext;
    VkFlags         flags;
    VkImageType     imageType;
    VkFormat        format;
    VkExtent3D      extent;
    uint32_t        mipLevels;
    uint32_t        arrayLayers;
    VkFlags         samples;
    VkImageTiling   tiling;
    VkFlags         usage;
    VkSharingMode   sharingMode;
    uint32_t        queueFamilyIndexCount;
    const uint32_t* pQueueFamilyIndices;
    VkImageLayout   initialLayout;
} VkImageCreateInfo;

typedef struct VkComponentMapping {
    VkComponentSwizzle r, g, b, a;
} VkComponentMapping;

typedef struct VkImageSubresourceRange {
    VkFlags  aspectMask;
    uint32_t baseMipLevel;
    uint32_t levelCount;
    uint32_t baseArrayLayer;
    uint32_t layerCount;
} VkImageSubresourceRange;

typedef struct VkImageViewCreateInfo {
    VkStructureType         sType;
    const void*             pNext;
    VkFlags                 flags;
    VkImage                 image;
    VkImageViewType         viewType;
    VkFormat                format;
    VkComponentMapping      components;
    VkImageSubresourceRange subresourceRange;
} VkImageViewCreateInfo;

typedef struct VkShaderModuleCreateInfo {
    VkStructureType sType;
    const void*     pNext;
    VkFlags         flags;
    size_t          codeSize;
    const uint32_t* pCode;
} VkShaderModuleCreateInfo;

typedef struct VkDescriptorSetLayoutBinding {
    uint32_t         binding;
    VkDescriptorType descriptorType;
    uint32_t         descriptorCount;
    VkFlags          stageFlags;
    const VkSampler* pImmutableSamplers;
} VkDescriptorSetLayoutBinding;

typedef struct VkDescriptorSetLayoutCreateInfo {
    VkStructureType                     sType;
    const void*                         pNext;
    VkFlags                             flags;
    uint32_t                            bindingCount;
    const VkDescriptorSetLayoutBinding* pBindings;
} VkDescriptorSetLayoutCreateInfo;

typedef struct VkPipelineLayoutCreateInfo {
    VkStructureType              sType;
    const void*                  pNext;
    VkFlags                      flags;
    uint32_t                     setLayoutCount;
    const VkDescriptorSetLayout* pSetLayouts;
    uint32_t                     pushConstantRangeCount;
    const void*                  pPushConstantRanges;
} VkPipelineLayoutCreateInfo;

typedef struct VkDescriptorPoolSize {
    VkDescriptorType type;
    uint32_t         descriptorCount;
} VkDescriptorPoolSize;

typedef struct VkDescriptorPoolCreateInfo {
    VkStructureType             sType;
    const void*                 pNext;
    VkFlags                     flags;
    uint32_t                    maxSets;
    uint32_t                    poolSizeCount;
    const VkDescriptorPoolSize* pPoolSizes;
} VkDescriptorPoolCreateInfo;

typedef struct VkDescriptorSetAllocateInfo {
    VkStructureType              sType;
    const void*                  pNext;
    VkDescriptorPool             descriptorPool;
    uint32_t                     descriptorSetCount;
    const VkDescriptorSetLayout* pSetLayouts;
} VkDescriptorSetAllocateInfo;

typedef struct VkDescriptorBufferInfo {
    VkBuffer     buffer;
    VkDeviceSize offset;
    VkDeviceSize range;
} VkDescriptorBufferInfo;

typedef struct VkWriteDescriptorSet {
    VkStructureType               sType;
    const void*                   pNext;
    VkDescriptorSet               dstSet;
    uint32_t                      dstBinding;
    uint32_t                      dstArrayElement;
    uint32_t                      descriptorCount;
    VkDescriptorType              descriptorType;
    const void*                   pImageInfo;
    const VkDescriptorBufferInfo* pBufferInfo;
    const VkBufferView*           pTexelBufferView;
} VkWriteDescriptorSet;

typedef struct VkAttachmentDescription {
    VkFlags             flags;
    VkFormat            format;
    VkFlags             samples;
    VkAttachmentLoadOp  loadOp;
    VkAttachmentStoreOp storeOp;
    VkAttachmentLoadOp  stencilLoadOp;
    VkAttachmentStoreOp stencilStoreOp;
    VkImageLayout       initialLayout;
    VkImageLayout       finalLayout;
} VkAttachmentDescription;

typedef struct VkAttachmentReference {
    uint32_t      attachment;
    VkImageLayout layout;
} VkAttachmentReference;

typedef struct VkSubpassDescription {
    VkFlags                      flags;
    VkPipelineBindPoint          pipelineBindPoint;
    uint32_t                     inputAttachmentCount;
    const VkAttachmentReference* pInputAttachments;
    uint32_t                     colorAttachmentCount;
    const VkAttachmentReference* pColorAttachments;
    const VkAttachmentReference* pResolveAttachments;
    const VkAttachmentReference* pDepthStencilAttachment;
    uint32_t                     preserveAttachmentCount;
    const uint32_t*              pPreserveAttachments;
} VkSubpassDescription;

typedef struct VkSubpassDependency {
    uint32_t srcSubpass;
    uint32_t dstSubpass;
    VkFlags  srcStageMask;
    VkFlags  dstStageMask;
    VkFlags  srcAccessMask;
    VkFlags  dstAccessMask;
    VkFlags  dependencyFlags;
} VkSubpassDependency;

typedef struct VkRenderPassCreateInfo {
    VkStructureType                sType;
    const void*                    pNext;
    VkFlags                        flags;
    uint32_t                       attachmentCount;
    const VkAttachmentDescription* pAttachments;
    uint32_t                       subpassCount;
    const VkSubpassDescription*    pSubpasses;
    uint32_t                       dependencyCount;
    const VkSubpassDependency*     pDependencies;
} VkRenderPassCreateInfo;

typedef struct VkFramebufferCreateInfo {
    VkStructureType    sType;
    const void*        pNext;
    VkFlags            flags;
    VkRenderPass       renderPass;
    uint32_t           attachmentCount;
    const VkImageView* pAttachments;
    uint32_t           width;
    uint32_t           height;
    uint32_t           layers;
} VkFramebufferCreateInfo;

typedef struct VkPipelineShaderStageCreateInfo {
    VkStructureType sType;
    const void*     pNext;
    VkFlags         flags;
    VkFlags         stage;
    VkShaderModule  module;
    const char*     pName;
    const void*     pSpecializationInfo;
} VkPipelineShaderStageCreateInfo;

typedef struct VkPipelineVertexInputStateCreateInfo {
    VkStructureType sType;
    const void*     pNext;
    VkFlags         flags;
    uint32_t        vertexBindingDescriptionCount;
    const void*     pVertexBindingDescriptions;
    uint32_t        vertexAttributeDescriptionCount;
    const void*     pVertexAttributeDescriptions;
} VkPipelineVertexInputStateCreateInfo;

typedef struct VkPipelineInputAssemblyStateCreateInfo {
    VkStructureType     sType;
    const void*         pNext;
    VkFlags             flags;
    VkPrimitiveTopology topology;
    VkBool32            primitiveRestartEnable;
} VkPipelineInputAssemblyStateCreateInfo;

typedef struct VkViewport {
    float x, y, width, height, minDepth, maxDepth;
} VkViewport;

typedef struct VkPipelineViewportStateCreateInfo {
    VkStructureType   sType;
    const void*       pNext;
    VkFlags           flags;
    uint32_t          viewportCount;
    const VkViewport* pViewports;
    uint32_t          scissorCount;
    const VkRect2D*   pScissors;
} VkPipelineViewportStateCreateInfo;

typedef struct VkPipelineRasterizationStateCreateInfo {
    VkStructureType sType;
    const void*     pNext;
    VkFlags         flags;
    VkBool32        depthClampEnable;
    VkBool32        rasterizerDiscardEnable;
    VkPolygonMode   polygonMode;
    VkFlags         cullMode;
    VkFrontFace     frontFace;
    VkBool32        depthBiasEnable;
    float           depthBiasConstantFactor;
    float           depthBiasClamp;
    float           depthBiasSlopeFactor;
    float           lineWidth;
} VkPipelineRasterizationStateCreateInfo;

typedef struct VkPipelineMultisampleStateCreateInfo {
    VkStructureType sType;
    const void*     pNext;
    VkFlags         flags;
    VkFlags         rasterizationSamples;
    VkBool32        sampleShadingEnable;
    float           minSampleShading;
    const uint32_t* pSampleMask;
    VkBool32        alphaToCoverageEnable;
    VkBool32        alphaToOneEnable;
} VkPipelineMultisampleStateCreateInfo;

typedef struct VkPipelineColorBlendAttachmentState {
    VkBool32      blendEnable;
    VkBlendFactor srcColorBlendFactor;
    VkBlendFactor dstColorBlendFactor;
    VkBlendOp     colorBlendOp;
    VkBlendFactor srcAlphaBlendFactor;
    VkBlendFactor dstAlphaBlendFactor;
    VkBlendOp     alphaBlendOp;
    VkFlags       colorWriteMask;
} VkPipelineColorBlendAttachmentState;

typedef struct VkPipelineColorBlendStateCreateInfo {
    VkStructureType                            sType;
    const void*                                pNext;
    VkFlags                                    flags;
    VkBool32                                   logicOpEnable;
    VkLogicOp                                  logicOp;
    uint32_t                                   attachmentCount;
    const VkPipelineColorBlendAttachmentState* pAttachments;
    float                                      blendConstants[4];
} VkPipelineColorBlendStateCreateInfo;

typedef struct VkPipelineDynamicStateCreateInfo {
    VkStructureType       sType;
    const void*           pNext;
    VkFlags               flags;
    uint32_t              dynamicStateCount;
    const VkDynamicState* pDynamicStates;
} VkPipelineDynamicStateCreateInfo;

typedef struct VkGraphicsPipelineCreateInfo {
    VkStructureType                               sType;
    const void*                                   pNext;
    VkFlags                                       flags;
    uint32_t                                      stageCount;
    const VkPipelineShaderStageCreateInfo*        pStages;
    const VkPipelineVertexInputStateCreateInfo*   pVertexInputState;
    const VkPipelineInputAssemblyStateCreateInfo* pInputAssemblyState;
    const void*                                   pTessellationState;
    const VkPipelineViewportStateCreateInfo*      pViewportState;
    const VkPipelineRasterizationStateCreateInfo* pRasterizationState;
    const VkPipelineMultisampleStateCreateInfo*   pMultisampleState;
    const void*                                   pDepthStencilState;
    const VkPipelineColorBlendStateCreateInfo*    pColorBlendState;
    const VkPipelineDynamicStateCreateInfo*       pDynamicState;
    VkPipelineLayout                              layout;
    VkRenderPass                                  renderPass;
    uint32_t                                      subpass;
    VkPipeline                                    basePipelineHandle;
    int32_t                                       basePipelineIndex;
} VkGraphicsPipelineCreateInfo;

typedef struct VkComputePipelineCreateInfo {
    VkStructureType                 sType;
    const void*                     pNext;
    VkFlags                         flags;
    VkPipelineShaderStageCreateInfo stage;
    VkPipelineLayout                layout;
    VkPipeline                      basePipelineHandle;
    int32_t                         basePipelineIndex;
} VkComputePipelineCreateInfo;

typedef struct VkCommandPoolCreateInfo {
    VkStructureType sType;
    const void*     pNext;
    VkFlags         flags;
    uint32_t        queueFamilyIndex;
} VkCommandPoolCreateInfo;

typedef struct VkCommandBufferAllocateInfo {
    VkStructureType      sType;
    const void*          pNext;
    VkCommandPool        commandPool;
    VkCommandBufferLevel level;
    uint32_t             commandBufferCount;
} VkCommandBufferAllocateInfo;

typedef struct VkCommandBufferBeginInfo {
    VkStructureType sType;
    const void*     pNext;
    VkFlags         flags;
    const void*     pInheritanceInfo;
} VkCommandBufferBeginInfo;

typedef union VkClearValue {
    float    float32[4];
    int32_t  int32[4];
    uint32_t uint32[4];
} VkClearValue;

typedef struct VkRenderPassBeginInfo {
    VkStructureType     sType;
    const void*         pNext;
    VkRenderPass        renderPass;
    VkFramebuffer       framebuffer;
    VkRect2D            renderArea;
    uint32_t            clearValueCount;
    const VkClearValue* pClearValues;
} VkRenderPassBeginInfo;

typedef struct VkSubmitInfo {
    VkStructureType        sType;
    const void*            pNext;
    uint32_t               waitSemaphoreCount;
    const VkSemaphore*     pWaitSemaphores;
    const VkFlags*         pWaitDstStageMask;
    uint32_t               commandBufferCount;
    const VkCommandBuffer* pCommandBuffers;
    uint32_t               signalSemaphoreCount;
    const VkSemaphore*     pSignalSemaphores;
} VkSubmitInfo;

typedef struct VkFenceCreateInfo {
    VkStructureType sType;
    const void*     pNext;
    VkFlags         flags;
} VkFenceCreateInfo;

typedef struct VkMemoryBarrier {
    VkStructureType sType;
    const void*     pNext;
    VkFlags         srcAccessMask;
    VkFlags         dstAccessMask;
} VkMemoryBarrier;

typedef struct VkImageSubresourceLayers {
    VkFlags  aspectMask;
    uint32_t mipLevel;
    uint32_t baseArrayLayer;
    uint32_t layerCount;
} VkImageSubresourceLayers;

typedef struct VkBufferImageCopy {
    VkDeviceSize             bufferOffset;
    uint32_t                 bufferRowLength;
    uint32_t                 bufferImageHeight;
    VkImageSubresourceLayers imageSubresource;
    VkOffset3D               imageOffset;
    VkExtent3D               imageExtent;
} VkBufferImageCopy;

/* Function pointer types */
typedef void (MUD_VKAPI_PTR *PFN_vkVoidFunction)(void);
typedef PFN_vkVoidFunction (MUD_VKAPI_PTR *PFN_vkGetInstanceProcAddr)(VkInstance, const char*);
typedef PFN_vkVoidFunction (MUD_VKAPI_PTR *PFN_vkGetDeviceProcAddr)(VkDevice, const char*);

typedef VkResult (MUD_VKAPI_PTR *PFN_vkCreateInstance)(const VkInstanceCreateInfo*, const void*, VkInstance*);
typedef void     (MUD_VKAPI_PTR *PFN_vkDestroyInstance)(VkInstance, const void*);
typedef VkResult (MUD_VKAPI_PTR *PFN_vkEnumeratePhysicalDevices)(VkInstance, uint32_t*, VkPhysicalDevice*);
typedef void     (MUD_VKAPI_PTR *PFN_vkGetPhysicalDeviceProperties)(VkPhysicalDevice, VkPhysicalDevicePropertiesRaw*);
typedef void     (MUD_VKAPI_PTR *PFN_vkGetPhysicalDeviceQueueFamilyProperties)(VkPhysicalDevice, uint32_t*, VkQueueFamilyProperties*);
typedef void     (MUD_VKAPI_PTR *PFN_vkGetPhysicalDeviceMemoryProperties)(VkPhysicalDevice, VkPhysicalDeviceMemoryProperties*);
typedef VkResult (MUD_VKAPI_PTR *PFN_vkCreateDevice)(VkPhysicalDevice, const VkDeviceCreateInfo*, const void*, VkDevice*);

typedef void     (MUD_VKAPI_PTR *PFN_vkDestroyDevice)(VkDevice, const void*);
typedef void     (MUD_VKAPI_PTR *PFN_vkGetDeviceQueue)(VkDevice, uint32_t, uint32_t, VkQueue*);
typedef VkResult (MUD_VKAPI_PTR *PFN_vkDeviceWaitIdle)(VkDevice);
typedef VkResult (MUD_VKAPI_PTR *PFN_vkCreateBuffer)(VkDevice, const VkBufferCreateInfo*, const void*, VkBuffer*);
typedef void     (MUD_VKAPI_PTR *PFN_vkDestroyBuffer)(VkDevice, VkBuffer, const void*);
typedef void     (MUD_VKAPI_PTR *PFN_vkGetBufferMemoryRequirements)(VkDevice, VkBuffer, VkMemoryRequirements*);
typedef VkResult (MUD_VKAPI_PTR *PFN_vkBindBufferMemory)(VkDevice, VkBuffer, VkDeviceMemory, VkDeviceSize);
typedef VkResult (MUD_VKAPI_PTR *PFN_vkCreateImage)(VkDevice, const VkImageCreateInfo*, const void*, VkImage*);
typedef void     (MUD_VKAPI_PTR *PFN_vkDestroyImage)(VkDevice, VkImage, const void*);
typedef void     (MUD_VKAPI_PTR *PFN_vkGetImageMemoryRequirements)(VkDevice, VkImage, VkMemoryRequirements*);
typedef VkResult (MUD_VKAPI_PTR *PFN_vkBindImageMemory)(VkDevice, VkImage, VkDeviceMemory, VkDeviceSize);
typedef VkResult (MUD_VKAPI_PTR *PFN_vkCreateImageView)(VkDevice, const VkImageViewCreateInfo*, const void*, VkImageView*);
typedef void     (MUD_VKAPI_PTR *PFN_vkDestroyImageView)(VkDevice, VkImageView, const void*);
typedef VkResult (MUD_VKAPI_PTR *PFN_vkAllocateMemory)(VkDevice, const VkMemoryAllocateInfo*, const void*, VkDeviceMemory*);
typedef void     (MUD_VKAPI_PTR *PFN_vkFreeMemory)(VkDevice, VkDeviceMemory, const void*);
typedef VkResult (MUD_VKAPI_PTR *PFN_vkMapMemory)(VkDevice, VkDeviceMemory, VkDeviceSize, VkDeviceSize, VkFlags, void**);
typedef void     (MUD_VKAPI_PTR *PFN_vkUnmapMemory)(VkDevice, VkDeviceMemory);
typedef VkResult (MUD_VKAPI_PTR *PFN_vkFlushMappedMemoryRanges)(VkDevice, uint32_t, const VkMappedMemoryRange*);
typedef VkResult (MUD_VKAPI_PTR *PFN_vkInvalidateMappedMemoryRanges)(VkDevice, uint32_t, const VkMappedMemoryRange*);
typedef VkResult (MUD_VKAPI_PTR *PFN_vkCreateShaderModule)(VkDevice, const VkShaderModuleCreateInfo*, const void*, VkShaderModule*);
typedef void     (MUD_VKAPI_PTR *PFN_vkDestroyShaderModule)(VkDevice, VkShaderModule, const void*);
typedef VkResult (MUD_VKAPI_PTR *PFN_vkCreateDescriptorSetLayout)(VkDevice, const VkDescriptorSetLayoutCreateInfo*, const void*, VkDescriptorSetLayout*);
typedef void     (MUD_VKAPI_PTR *PFN_vkDestroyDescriptorSetLayout)(VkDevice, VkDescriptorSetLayout, const void*);
typedef VkResult (MUD_VKAPI_PTR *PFN_vkCreatePipelineLayout)(VkDevice, const VkPipelineLayoutCreateInfo*, const void*, VkPipelineLayout*);
typedef void     (MUD_VKAPI_PTR *PFN_vkDestroyPipelineLayout)(VkDevice, VkPipelineLayout, const void*);
typedef VkResult (MUD_VKAPI_PTR *PFN_vkCreateDescriptorPool)(VkDevice, const VkDescriptorPoolCreateInfo*, const void*, VkDescriptorPool*);
typedef void     (MUD_VKAPI_PTR *PFN_vkDestroyDescriptorPool)(VkDevice, VkDescriptorPool, const void*);
typedef VkResult (MUD_VKAPI_PTR *PFN_vkAllocateDescriptorSets)(VkDevice, const VkDescriptorSetAllocateInfo*, VkDescriptorSet*);
typedef void     (MUD_VKAPI_PTR *PFN_vkUpdateDescriptorSets)(VkDevice, uint32_t, const VkWriteDescriptorSet*, uint32_t, const void*);
typedef VkResult (MUD_VKAPI_PTR *PFN_vkCreateRenderPass)(VkDevice, const VkRenderPassCreateInfo*, const void*, VkRenderPass*);
typedef void     (MUD_VKAPI_PTR *PFN_vkDestroyRenderPass)(VkDevice, VkRenderPass, const void*);
typedef VkResult (MUD_VKAPI_PTR *PFN_vkCreateFramebuffer)(VkDevice, const VkFramebufferCreateInfo*, const void*, VkFramebuffer*);
typedef void     (MUD_VKAPI_PTR *PFN_vkDestroyFramebuffer)(VkDevice, VkFramebuffer, const void*);
typedef VkResult (MUD_VKAPI_PTR *PFN_vkCreateGraphicsPipelines)(VkDevice, VkPipelineCache, uint32_t, const VkGraphicsPipelineCreateInfo*, const void*, VkPipeline*);
typedef VkResult (MUD_VKAPI_PTR *PFN_vkCreateComputePipelines)(VkDevice, VkPipelineCache, uint32_t, const VkComputePipelineCreateInfo*, const void*, VkPipeline*);
typedef void     (MUD_VKAPI_PTR *PFN_vkDestroyPipeline)(VkDevice, VkPipeline, const void*);
typedef VkResult (MUD_VKAPI_PTR *PFN_vkCreateCommandPool)(VkDevice, const VkCommandPoolCreateInfo*, const void*, VkCommandPool*);
typedef void     (MUD_VKAPI_PTR *PFN_vkDestroyCommandPool)(VkDevice, VkCommandPool, const void*);
typedef VkResult (MUD_VKAPI_PTR *PFN_vkAllocateCommandBuffers)(VkDevice, const VkCommandBufferAllocateInfo*, VkCommandBuffer*);
typedef VkResult (MUD_VKAPI_PTR *PFN_vkResetCommandBuffer)(VkCommandBuffer, VkFlags);
typedef VkResult (MUD_VKAPI_PTR *PFN_vkBeginCommandBuffer)(VkCommandBuffer, const VkCommandBufferBeginInfo*);
typedef VkResult (MUD_VKAPI_PTR *PFN_vkEndCommandBuffer)(VkCommandBuffer);
typedef VkResult (MUD_VKAPI_PTR *PFN_vkCreateFence)(VkDevice, const VkFenceCreateInfo*, const void*, VkFence*);
typedef void     (MUD_VKAPI_PTR *PFN_vkDestroyFence)(VkDevice, VkFence, const void*);
typedef VkResult (MUD_VKAPI_PTR *PFN_vkResetFences)(VkDevice, uint32_t, const VkFence*);
typedef VkResult (MUD_VKAPI_PTR *PFN_vkWaitForFences)(VkDevice, uint32_t, const VkFence*, VkBool32, uint64_t);
typedef VkResult (MUD_VKAPI_PTR *PFN_vkQueueSubmit)(VkQueue, uint32_t, const VkSubmitInfo*, VkFence);
typedef void     (MUD_VKAPI_PTR *PFN_vkCmdBindPipeline)(VkCommandBuffer, VkPipelineBindPoint, VkPipeline);
typedef void     (MUD_VKAPI_PTR *PFN_vkCmdBindDescriptorSets)(VkCommandBuffer, VkPipelineBindPoint, VkPipelineLayout, uint32_t, uint32_t, const VkDescriptorSet*, uint32_t, const uint32_t*);
typedef void     (MUD_VKAPI_PTR *PFN_vkCmdDispatch)(VkCommandBuffer, uint32_t, uint32_t, uint32_t);
typedef void     (MUD_VKAPI_PTR *PFN_vkCmdFillBuffer)(VkCommandBuffer, VkBuffer, VkDeviceSize, VkDeviceSize, uint32_t);
typedef void     (MUD_VKAPI_PTR *PFN_vkCmdPipelineBarrier)(VkCommandBuffer, VkFlags, VkFlags, VkFlags, uint32_t, const VkMemoryBarrier*, uint32_t, const void*, uint32_t, const void*);
typedef void     (MUD_VKAPI_PTR *PFN_vkCmdBeginRenderPass)(VkCommandBuffer, const VkRenderPassBeginInfo*, uint32_t);
typedef void     (MUD_VKAPI_PTR *PFN_vkCmdEndRenderPass)(VkCommandBuffer);
typedef void     (MUD_VKAPI_PTR *PFN_vkCmdSetViewport)(VkCommandBuffer, uint32_t, uint32_t, const VkViewport*);
typedef void     (MUD_VKAPI_PTR *PFN_vkCmdSetScissor)(VkCommandBuffer, uint32_t, uint32_t, const VkRect2D*);
typedef void     (MUD_VKAPI_PTR *PFN_vkCmdDraw)(VkCommandBuffer, uint32_t, uint32_t, uint32_t, uint32_t);
typedef void     (MUD_VKAPI_PTR *PFN_vkCmdCopyImageToBuffer)(VkCommandBuffer, VkImage, VkImageLayout, VkBuffer, uint32_t, const VkBufferImageCopy*);

/* --- Shared Dynamically-Loaded Vulkan Context --- */

typedef struct MudVkContext {
#ifdef _WIN32
    HMODULE lib;
#else
    void*   lib;
#endif
    int32_t  probe_done;
    int32_t  available;
    uint32_t ref_count;

    VkInstance                       instance;
    VkPhysicalDevice                 phys_dev;
    VkDevice                         device;
    VkQueue                          queue;
    uint32_t                         queue_family;
    VkPhysicalDeviceMemoryProperties mem_props;

    PFN_vkGetInstanceProcAddr                  get_inst_proc;
    PFN_vkGetDeviceProcAddr                    get_dev_proc;
    PFN_vkCreateInstance                       create_instance;
    PFN_vkDestroyInstance                      destroy_instance;
    PFN_vkEnumeratePhysicalDevices             enum_phys_devs;
    PFN_vkGetPhysicalDeviceProperties          get_phys_props;
    PFN_vkGetPhysicalDeviceQueueFamilyProperties get_queue_props;
    PFN_vkGetPhysicalDeviceMemoryProperties    get_mem_props;
    PFN_vkCreateDevice                         create_device;

    PFN_vkDestroyDevice                        destroy_device;
    PFN_vkGetDeviceQueue                       get_device_queue;
    PFN_vkDeviceWaitIdle                       device_wait_idle;
    PFN_vkCreateBuffer                         create_buffer;
    PFN_vkDestroyBuffer                        destroy_buffer;
    PFN_vkGetBufferMemoryRequirements          get_buf_mem_req;
    PFN_vkBindBufferMemory                     bind_buf_mem;
    PFN_vkCreateImage                          create_image;
    PFN_vkDestroyImage                         destroy_image;
    PFN_vkGetImageMemoryRequirements           get_img_mem_req;
    PFN_vkBindImageMemory                      bind_img_mem;
    PFN_vkCreateImageView                      create_image_view;
    PFN_vkDestroyImageView                     destroy_image_view;
    PFN_vkAllocateMemory                       alloc_mem;
    PFN_vkFreeMemory                           free_mem;
    PFN_vkMapMemory                            map_mem;
    PFN_vkUnmapMemory                          unmap_mem;
    PFN_vkFlushMappedMemoryRanges              flush_mem;
    PFN_vkInvalidateMappedMemoryRanges         inval_mem;
    PFN_vkCreateShaderModule                   create_shader_mod;
    PFN_vkDestroyShaderModule                  destroy_shader_mod;
    PFN_vkCreateDescriptorSetLayout            create_dsl;
    PFN_vkDestroyDescriptorSetLayout           destroy_dsl;
    PFN_vkCreatePipelineLayout                 create_pipe_layout;
    PFN_vkDestroyPipelineLayout                destroy_pipe_layout;
    PFN_vkCreateDescriptorPool                 create_desc_pool;
    PFN_vkDestroyDescriptorPool                destroy_desc_pool;
    PFN_vkAllocateDescriptorSets               alloc_desc_sets;
    PFN_vkUpdateDescriptorSets                 update_desc_sets;
    PFN_vkCreateRenderPass                     create_render_pass;
    PFN_vkDestroyRenderPass                    destroy_render_pass;
    PFN_vkCreateFramebuffer                    create_framebuffer;
    PFN_vkDestroyFramebuffer                   destroy_framebuffer;
    PFN_vkCreateGraphicsPipelines              create_gfx_pipes;
    PFN_vkCreateComputePipelines               create_comp_pipes;
    PFN_vkDestroyPipeline                      destroy_pipeline;
    PFN_vkCreateCommandPool                    create_cmd_pool;
    PFN_vkDestroyCommandPool                   destroy_cmd_pool;
    PFN_vkAllocateCommandBuffers               alloc_cmd_bufs;
    PFN_vkResetCommandBuffer                   reset_cmd_buf;
    PFN_vkBeginCommandBuffer                   begin_cmd_buf;
    PFN_vkEndCommandBuffer                     end_cmd_buf;
    PFN_vkCreateFence                          create_fence;
    PFN_vkDestroyFence                         destroy_fence;
    PFN_vkResetFences                          reset_fences;
    PFN_vkWaitForFences                        wait_fences;
    PFN_vkQueueSubmit                          queue_submit;
    PFN_vkCmdBindPipeline                      cmd_bind_pipe;
    PFN_vkCmdBindDescriptorSets                cmd_bind_desc;
    PFN_vkCmdDispatch                          cmd_dispatch;
    PFN_vkCmdFillBuffer                        cmd_fill_buf;
    PFN_vkCmdPipelineBarrier                   cmd_barrier;
    PFN_vkCmdBeginRenderPass                   cmd_begin_rp;
    PFN_vkCmdEndRenderPass                     cmd_end_rp;
    PFN_vkCmdSetViewport                       cmd_set_vp;
    PFN_vkCmdSetScissor                        cmd_set_scissor;
    PFN_vkCmdDraw                              cmd_draw;
    PFN_vkCmdCopyImageToBuffer                 cmd_copy_img_to_buf;
} MudVkContext;

static MudVkContext g_vk;

#ifdef _WIN32
static INIT_ONCE        g_vk_lock_once = INIT_ONCE_STATIC_INIT;
static CRITICAL_SECTION g_vk_lock;
static BOOL CALLBACK mud_vk_init_lock_cb(PINIT_ONCE once, PVOID param, PVOID* ctx) {
    (void)once; (void)param; (void)ctx;
    InitializeCriticalSection(&g_vk_lock);
    return TRUE;
}
static void mud_vk_lock(void) {
    InitOnceExecuteOnce(&g_vk_lock_once, mud_vk_init_lock_cb, NULL, NULL);
    EnterCriticalSection(&g_vk_lock);
}
static void mud_vk_unlock(void) {
    LeaveCriticalSection(&g_vk_lock);
}
#else
static pthread_mutex_t g_vk_lock = PTHREAD_MUTEX_INITIALIZER;
static void mud_vk_lock(void)   { pthread_mutex_lock(&g_vk_lock); }
static void mud_vk_unlock(void) { pthread_mutex_unlock(&g_vk_lock); }
#endif

static void mud_vk_close_lib_locked(void) {
    if (!g_vk.lib) return;
#ifdef _WIN32
    FreeLibrary(g_vk.lib);
#else
    dlclose(g_vk.lib);
#endif
    g_vk.lib = NULL;
}

static void mud_vk_destroy_device_locked(void) {
    if (g_vk.device && g_vk.destroy_device) {
        if (g_vk.device_wait_idle) g_vk.device_wait_idle(g_vk.device);
        g_vk.destroy_device(g_vk.device, NULL);
    }
    g_vk.device = NULL;
    g_vk.queue = NULL;
    g_vk.phys_dev = NULL;
    if (g_vk.instance && g_vk.destroy_instance) {
        g_vk.destroy_instance(g_vk.instance, NULL);
    }
    g_vk.instance = NULL;
    mud_vk_close_lib_locked();
}

static int32_t mud_vk_find_mem_type(uint32_t type_bits, VkFlags required, VkFlags preferred, uint32_t* out_idx) {
    if (preferred != 0u) {
        for (uint32_t i = 0; i < g_vk.mem_props.memoryTypeCount; ++i) {
            if ((type_bits & (1u << i)) != 0u &&
                (g_vk.mem_props.memoryTypes[i].propertyFlags & (required | preferred)) == (required | preferred)) {
                *out_idx = i;
                return 1;
            }
        }
    }
    for (uint32_t i = 0; i < g_vk.mem_props.memoryTypeCount; ++i) {
        if ((type_bits & (1u << i)) != 0u &&
            (g_vk.mem_props.memoryTypes[i].propertyFlags & required) == required) {
            *out_idx = i;
            return 1;
        }
    }
    return 0;
}

static int32_t mud_vk_acquire_context_locked(void) {
    if (g_vk.device) {
        g_vk.ref_count += 1u;
        return 1;
    }
    if (g_vk.probe_done && !g_vk.available) {
        return 0;
    }
    g_vk.probe_done = 1;
    g_vk.available = 0;

    /* 1. Dynamically open platform Vulkan loader without any SDK link dependency. */
#ifdef _WIN32
    g_vk.lib = LoadLibraryA("vulkan-1.dll");
    if (!g_vk.lib) return 0;
    FARPROC proc = GetProcAddress(g_vk.lib, "vkGetInstanceProcAddr");
    if (!proc) { mud_vk_close_lib_locked(); return 0; }
    memcpy(&g_vk.get_inst_proc, &proc, sizeof(g_vk.get_inst_proc));
#else
    g_vk.lib = dlopen("libvulkan.so.1", RTLD_NOW | RTLD_LOCAL);
    if (!g_vk.lib) {
        g_vk.lib = dlopen("libvulkan.so", RTLD_NOW | RTLD_LOCAL);
    }
    if (!g_vk.lib) return 0;
    void* sym = dlsym(g_vk.lib, "vkGetInstanceProcAddr");
    if (!sym) { mud_vk_close_lib_locked(); return 0; }
    memcpy(&g_vk.get_inst_proc, &sym, sizeof(g_vk.get_inst_proc));
#endif

    #define LOAD_GLOBAL(field, name) \
        do { \
            PFN_vkVoidFunction _f = g_vk.get_inst_proc(NULL, name); \
            if (!_f) { mud_vk_destroy_device_locked(); return 0; } \
            memcpy(&g_vk.field, &_f, sizeof(g_vk.field)); \
        } while (0)

    LOAD_GLOBAL(create_instance, "vkCreateInstance");
    #undef LOAD_GLOBAL

    /* 2. Create Vulkan 1.1 instance (required for SPIR-V 1.3 emitted by mud-naga). */
    VkApplicationInfo app;
    memset(&app, 0, sizeof(app));
    app.sType = MUD_VK_STYPE_APPLICATION_INFO;
    app.pApplicationName = "MUD";
    app.applicationVersion = MUD_VK_MAKE_VERSION(1, 0, 0);
    app.pEngineName = "MUD";
    app.engineVersion = MUD_VK_MAKE_VERSION(1, 0, 0);
    app.apiVersion = MUD_VK_MAKE_VERSION(1, 1, 0);

    VkInstanceCreateInfo ici;
    memset(&ici, 0, sizeof(ici));
    ici.sType = MUD_VK_STYPE_INSTANCE_CREATE_INFO;
    ici.pApplicationInfo = &app;

    if (g_vk.create_instance(&ici, NULL, &g_vk.instance) != MUD_VK_SUCCESS || !g_vk.instance) {
        mud_vk_destroy_device_locked();
        return 0;
    }

    #define LOAD_INST(field, name) \
        do { \
            PFN_vkVoidFunction _f = g_vk.get_inst_proc(g_vk.instance, name); \
            if (!_f) { mud_vk_destroy_device_locked(); return 0; } \
            memcpy(&g_vk.field, &_f, sizeof(g_vk.field)); \
        } while (0)

    LOAD_INST(destroy_instance, "vkDestroyInstance");
    LOAD_INST(enum_phys_devs, "vkEnumeratePhysicalDevices");
    LOAD_INST(get_phys_props, "vkGetPhysicalDeviceProperties");
    LOAD_INST(get_queue_props, "vkGetPhysicalDeviceQueueFamilyProperties");
    LOAD_INST(get_mem_props, "vkGetPhysicalDeviceMemoryProperties");
    LOAD_INST(create_device, "vkCreateDevice");
    LOAD_INST(get_dev_proc, "vkGetDeviceProcAddr");
    #undef LOAD_INST

    /* 3. Pick a Vulkan 1.1+ physical device with a Graphics+Compute queue family. */
    uint32_t dev_count = 0;
    if (g_vk.enum_phys_devs(g_vk.instance, &dev_count, NULL) != MUD_VK_SUCCESS || dev_count == 0u) {
        mud_vk_destroy_device_locked();
        return 0;
    }
    VkPhysicalDevice* devs = (VkPhysicalDevice*)calloc(dev_count, sizeof(VkPhysicalDevice));
    if (!devs) {
        mud_vk_destroy_device_locked();
        return 0;
    }
    if (g_vk.enum_phys_devs(g_vk.instance, &dev_count, devs) != MUD_VK_SUCCESS) {
        free(devs);
        mud_vk_destroy_device_locked();
        return 0;
    }

    VkPhysicalDevice chosen = NULL;
    uint32_t chosen_qf = 0u;
    int best_score = -1;
    const uint32_t min_api = MUD_VK_MAKE_VERSION(1, 1, 0);

    for (uint32_t i = 0; i < dev_count; ++i) {
        VkPhysicalDevicePropertiesRaw props;
        memset(&props, 0, sizeof(props));
        g_vk.get_phys_props(devs[i], &props);
        if (props.apiVersion < min_api) continue;

        uint32_t qf_count = 0;
        g_vk.get_queue_props(devs[i], &qf_count, NULL);
        if (qf_count == 0u) continue;
        VkQueueFamilyProperties* qfs = (VkQueueFamilyProperties*)calloc(qf_count, sizeof(VkQueueFamilyProperties));
        if (!qfs) continue;
        g_vk.get_queue_props(devs[i], &qf_count, qfs);

        uint32_t found_qf = UINT32_MAX;
        for (uint32_t q = 0; q < qf_count; ++q) {
            if (qfs[q].queueCount > 0u &&
                (qfs[q].queueFlags & (MUD_VK_QUEUE_GRAPHICS_BIT | MUD_VK_QUEUE_COMPUTE_BIT)) ==
                    (MUD_VK_QUEUE_GRAPHICS_BIT | MUD_VK_QUEUE_COMPUTE_BIT)) {
                found_qf = q;
                break;
            }
        }
        free(qfs);
        if (found_qf == UINT32_MAX) continue;

        /* Prefer discrete (2), then integrated (1), then virtual (3), then CPU (4). */
        int score = 10;
        if (props.deviceType == 2u) score = 40;
        else if (props.deviceType == 1u) score = 30;
        else if (props.deviceType == 3u) score = 20;
        if (score > best_score) {
            best_score = score;
            chosen = devs[i];
            chosen_qf = found_qf;
        }
    }
    free(devs);

    if (!chosen) {
        mud_vk_destroy_device_locked();
        return 0;
    }

    g_vk.phys_dev = chosen;
    g_vk.queue_family = chosen_qf;
    g_vk.get_mem_props(chosen, &g_vk.mem_props);

    /* 4. Create logical device & queue. */
    float prio = 1.0f;
    VkDeviceQueueCreateInfo qci;
    memset(&qci, 0, sizeof(qci));
    qci.sType = MUD_VK_STYPE_DEVICE_QUEUE_CREATE_INFO;
    qci.queueFamilyIndex = chosen_qf;
    qci.queueCount = 1u;
    qci.pQueuePriorities = &prio;

    VkDeviceCreateInfo dci;
    memset(&dci, 0, sizeof(dci));
    dci.sType = MUD_VK_STYPE_DEVICE_CREATE_INFO;
    dci.queueCreateInfoCount = 1u;
    dci.pQueueCreateInfos = &qci;

    if (g_vk.create_device(chosen, &dci, NULL, &g_vk.device) != MUD_VK_SUCCESS || !g_vk.device) {
        mud_vk_destroy_device_locked();
        return 0;
    }

    #define LOAD_DEV(field, name) \
        do { \
            PFN_vkVoidFunction _f = g_vk.get_dev_proc(g_vk.device, name); \
            if (!_f) { mud_vk_destroy_device_locked(); return 0; } \
            memcpy(&g_vk.field, &_f, sizeof(g_vk.field)); \
        } while (0)

    LOAD_DEV(destroy_device, "vkDestroyDevice");
    LOAD_DEV(get_device_queue, "vkGetDeviceQueue");
    LOAD_DEV(device_wait_idle, "vkDeviceWaitIdle");
    LOAD_DEV(create_buffer, "vkCreateBuffer");
    LOAD_DEV(destroy_buffer, "vkDestroyBuffer");
    LOAD_DEV(get_buf_mem_req, "vkGetBufferMemoryRequirements");
    LOAD_DEV(bind_buf_mem, "vkBindBufferMemory");
    LOAD_DEV(create_image, "vkCreateImage");
    LOAD_DEV(destroy_image, "vkDestroyImage");
    LOAD_DEV(get_img_mem_req, "vkGetImageMemoryRequirements");
    LOAD_DEV(bind_img_mem, "vkBindImageMemory");
    LOAD_DEV(create_image_view, "vkCreateImageView");
    LOAD_DEV(destroy_image_view, "vkDestroyImageView");
    LOAD_DEV(alloc_mem, "vkAllocateMemory");
    LOAD_DEV(free_mem, "vkFreeMemory");
    LOAD_DEV(map_mem, "vkMapMemory");
    LOAD_DEV(unmap_mem, "vkUnmapMemory");
    LOAD_DEV(flush_mem, "vkFlushMappedMemoryRanges");
    LOAD_DEV(inval_mem, "vkInvalidateMappedMemoryRanges");
    LOAD_DEV(create_shader_mod, "vkCreateShaderModule");
    LOAD_DEV(destroy_shader_mod, "vkDestroyShaderModule");
    LOAD_DEV(create_dsl, "vkCreateDescriptorSetLayout");
    LOAD_DEV(destroy_dsl, "vkDestroyDescriptorSetLayout");
    LOAD_DEV(create_pipe_layout, "vkCreatePipelineLayout");
    LOAD_DEV(destroy_pipe_layout, "vkDestroyPipelineLayout");
    LOAD_DEV(create_desc_pool, "vkCreateDescriptorPool");
    LOAD_DEV(destroy_desc_pool, "vkDestroyDescriptorPool");
    LOAD_DEV(alloc_desc_sets, "vkAllocateDescriptorSets");
    LOAD_DEV(update_desc_sets, "vkUpdateDescriptorSets");
    LOAD_DEV(create_render_pass, "vkCreateRenderPass");
    LOAD_DEV(destroy_render_pass, "vkDestroyRenderPass");
    LOAD_DEV(create_framebuffer, "vkCreateFramebuffer");
    LOAD_DEV(destroy_framebuffer, "vkDestroyFramebuffer");
    LOAD_DEV(create_gfx_pipes, "vkCreateGraphicsPipelines");
    LOAD_DEV(create_comp_pipes, "vkCreateComputePipelines");
    LOAD_DEV(destroy_pipeline, "vkDestroyPipeline");
    LOAD_DEV(create_cmd_pool, "vkCreateCommandPool");
    LOAD_DEV(destroy_cmd_pool, "vkDestroyCommandPool");
    LOAD_DEV(alloc_cmd_bufs, "vkAllocateCommandBuffers");
    LOAD_DEV(reset_cmd_buf, "vkResetCommandBuffer");
    LOAD_DEV(begin_cmd_buf, "vkBeginCommandBuffer");
    LOAD_DEV(end_cmd_buf, "vkEndCommandBuffer");
    LOAD_DEV(create_fence, "vkCreateFence");
    LOAD_DEV(destroy_fence, "vkDestroyFence");
    LOAD_DEV(reset_fences, "vkResetFences");
    LOAD_DEV(wait_fences, "vkWaitForFences");
    LOAD_DEV(queue_submit, "vkQueueSubmit");
    LOAD_DEV(cmd_bind_pipe, "vkCmdBindPipeline");
    LOAD_DEV(cmd_bind_desc, "vkCmdBindDescriptorSets");
    LOAD_DEV(cmd_dispatch, "vkCmdDispatch");
    LOAD_DEV(cmd_fill_buf, "vkCmdFillBuffer");
    LOAD_DEV(cmd_barrier, "vkCmdPipelineBarrier");
    LOAD_DEV(cmd_begin_rp, "vkCmdBeginRenderPass");
    LOAD_DEV(cmd_end_rp, "vkCmdEndRenderPass");
    LOAD_DEV(cmd_set_vp, "vkCmdSetViewport");
    LOAD_DEV(cmd_set_scissor, "vkCmdSetScissor");
    LOAD_DEV(cmd_draw, "vkCmdDraw");
    LOAD_DEV(cmd_copy_img_to_buf, "vkCmdCopyImageToBuffer");
    #undef LOAD_DEV

    g_vk.get_device_queue(g_vk.device, chosen_qf, 0u, &g_vk.queue);
    if (!g_vk.queue) {
        mud_vk_destroy_device_locked();
        return 0;
    }

    g_vk.available = 1;
    g_vk.ref_count = 1u;
    return 1;
}

static void mud_vk_release_context_locked(void) {
    if (g_vk.ref_count > 0u) {
        g_vk.ref_count -= 1u;
    }
    if (g_vk.ref_count == 0u && g_vk.device) {
        mud_vk_destroy_device_locked();
        g_vk.probe_done = 0;
    }
}

/* --- Buffer & Target Allocation Helpers --- */

typedef struct MudVkBuffer {
    VkBuffer       buffer;
    VkDeviceMemory memory;
    VkDeviceSize   size;
    void*          mapped;
    int32_t        coherent;
} MudVkBuffer;

static void mud_vk_buffer_destroy(MudVkBuffer* b) {
    if (!b || !g_vk.device) return;
    if (b->mapped && b->memory != MUD_VK_NULL_ND) {
        g_vk.unmap_mem(g_vk.device, b->memory);
        b->mapped = NULL;
    }
    if (b->buffer != MUD_VK_NULL_ND) {
        g_vk.destroy_buffer(g_vk.device, b->buffer, NULL);
        b->buffer = MUD_VK_NULL_ND;
    }
    if (b->memory != MUD_VK_NULL_ND) {
        g_vk.free_mem(g_vk.device, b->memory, NULL);
        b->memory = MUD_VK_NULL_ND;
    }
    b->size = 0;
    b->coherent = 0;
}

static int32_t mud_vk_buffer_create(
    MudVkBuffer* out,
    VkDeviceSize size,
    VkFlags      usage,
    VkFlags      req_mem,
    VkFlags      pref_mem,
    int32_t      map_host
) {
    memset(out, 0, sizeof(*out));
    VkDeviceSize aligned = (size + 15ull) & ~15ull;
    if (aligned < 16ull) aligned = 16ull;

    VkBufferCreateInfo bci;
    memset(&bci, 0, sizeof(bci));
    bci.sType = MUD_VK_STYPE_BUFFER_CREATE_INFO;
    bci.size = aligned;
    bci.usage = usage;
    bci.sharingMode = MUD_VK_SHARING_MODE_EXCLUSIVE;

    if (g_vk.create_buffer(g_vk.device, &bci, NULL, &out->buffer) != MUD_VK_SUCCESS) {
        return 0;
    }

    VkMemoryRequirements mr;
    memset(&mr, 0, sizeof(mr));
    g_vk.get_buf_mem_req(g_vk.device, out->buffer, &mr);

    uint32_t mem_idx = 0;
    if (!mud_vk_find_mem_type(mr.memoryTypeBits, req_mem, pref_mem, &mem_idx)) {
        mud_vk_buffer_destroy(out);
        return 0;
    }

    VkMemoryAllocateInfo mai;
    memset(&mai, 0, sizeof(mai));
    mai.sType = MUD_VK_STYPE_MEMORY_ALLOCATE_INFO;
    mai.allocationSize = mr.size;
    mai.memoryTypeIndex = mem_idx;

    if (g_vk.alloc_mem(g_vk.device, &mai, NULL, &out->memory) != MUD_VK_SUCCESS) {
        mud_vk_buffer_destroy(out);
        return 0;
    }
    if (g_vk.bind_buf_mem(g_vk.device, out->buffer, out->memory, 0) != MUD_VK_SUCCESS) {
        mud_vk_buffer_destroy(out);
        return 0;
    }

    out->size = aligned;
    out->coherent = ((g_vk.mem_props.memoryTypes[mem_idx].propertyFlags & MUD_VK_MEMORY_PROPERTY_HOST_COHERENT_BIT) != 0u) ? 1 : 0;

    if (map_host) {
        if (g_vk.map_mem(g_vk.device, out->memory, 0, aligned, 0u, &out->mapped) != MUD_VK_SUCCESS) {
            mud_vk_buffer_destroy(out);
            return 0;
        }
        memset(out->mapped, 0, (size_t)aligned);
        if (!out->coherent) {
            VkMappedMemoryRange rng;
            memset(&rng, 0, sizeof(rng));
            rng.sType = MUD_VK_STYPE_MAPPED_MEMORY_RANGE;
            rng.memory = out->memory;
            rng.offset = 0;
            rng.size = MUD_VK_WHOLE_SIZE;
            g_vk.flush_mem(g_vk.device, 1u, &rng);
        }
    }
    return 1;
}

/* --- Per-Shader State --- */

typedef struct MudVkResource {
    uint32_t              kind;
    uint32_t              vk_binding;
    uint32_t              stages;
    uint32_t              bytes;
    MudVkBuffer           buf;
    MudShaderUniformWord* values;
    uint32_t              value_count;
} MudVkResource;

typedef struct MudVkKernel {
    VkPipeline pipeline;
    uint32_t   groups[3];
} MudVkKernel;

struct MudVkShader {
    VkShaderModule        shader_mod;
    VkDescriptorSetLayout dsl;
    VkPipelineLayout      pipe_layout;
    VkDescriptorPool      desc_pool;
    VkDescriptorSet       desc_set;
    VkRenderPass          render_pass;
    VkPipeline            gfx_pipeline;
    VkCommandPool         cmd_pool;
    VkCommandBuffer       cmd_buf;
    VkFence               fence;

    MudVkBuffer           uniform_buf;
    MudVkResource*        resources;
    uint32_t              resource_count;
    MudVkKernel*          kernels;
    uint32_t              kernel_count;
    int32_t               needs_clear;

    /* Offscreen color target + host-visible readback staging buffer */
    VkImage               target_img;
    VkDeviceMemory        target_mem;
    VkImageView           target_view;
    VkFramebuffer         framebuffer;
    MudVkBuffer           readback_buf;
    uint32_t              tex_w;
    uint32_t              tex_h;
    uint8_t*              cpu_rgba;
    size_t                cpu_rgba_cap;
};

static void mud_vk_destroy_target(MudVkShader* sh) {
    if (!sh || !g_vk.device) return;
    if (sh->framebuffer != MUD_VK_NULL_ND) {
        g_vk.destroy_framebuffer(g_vk.device, sh->framebuffer, NULL);
        sh->framebuffer = MUD_VK_NULL_ND;
    }
    if (sh->target_view != MUD_VK_NULL_ND) {
        g_vk.destroy_image_view(g_vk.device, sh->target_view, NULL);
        sh->target_view = MUD_VK_NULL_ND;
    }
    if (sh->target_img != MUD_VK_NULL_ND) {
        g_vk.destroy_image(g_vk.device, sh->target_img, NULL);
        sh->target_img = MUD_VK_NULL_ND;
    }
    if (sh->target_mem != MUD_VK_NULL_ND) {
        g_vk.free_mem(g_vk.device, sh->target_mem, NULL);
        sh->target_mem = MUD_VK_NULL_ND;
    }
    mud_vk_buffer_destroy(&sh->readback_buf);
    sh->tex_w = 0;
    sh->tex_h = 0;
}

static int32_t mud_vk_ensure_target(MudVkShader* sh, uint32_t width, uint32_t height) {
    if (sh->target_img != MUD_VK_NULL_ND && sh->tex_w == width && sh->tex_h == height) {
        return 1;
    }
    mud_vk_destroy_target(sh);

    VkImageCreateInfo ici;
    memset(&ici, 0, sizeof(ici));
    ici.sType = MUD_VK_STYPE_IMAGE_CREATE_INFO;
    ici.imageType = MUD_VK_IMAGE_TYPE_2D;
    ici.format = MUD_VK_FORMAT_R8G8B8A8_UNORM;
    ici.extent.width = width;
    ici.extent.height = height;
    ici.extent.depth = 1u;
    ici.mipLevels = 1u;
    ici.arrayLayers = 1u;
    ici.samples = MUD_VK_SAMPLE_COUNT_1_BIT;
    ici.tiling = MUD_VK_IMAGE_TILING_OPTIMAL;
    ici.usage = MUD_VK_IMAGE_USAGE_COLOR_ATTACH_BIT | MUD_VK_IMAGE_USAGE_TRANSFER_SRC_BIT;
    ici.sharingMode = MUD_VK_SHARING_MODE_EXCLUSIVE;
    ici.initialLayout = MUD_VK_IMAGE_LAYOUT_UNDEFINED;

    if (g_vk.create_image(g_vk.device, &ici, NULL, &sh->target_img) != MUD_VK_SUCCESS) {
        return 0;
    }

    VkMemoryRequirements mr;
    memset(&mr, 0, sizeof(mr));
    g_vk.get_img_mem_req(g_vk.device, sh->target_img, &mr);

    uint32_t mem_idx = 0;
    if (!mud_vk_find_mem_type(mr.memoryTypeBits, 0u, MUD_VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT, &mem_idx)) {
        mud_vk_destroy_target(sh);
        return 0;
    }

    VkMemoryAllocateInfo mai;
    memset(&mai, 0, sizeof(mai));
    mai.sType = MUD_VK_STYPE_MEMORY_ALLOCATE_INFO;
    mai.allocationSize = mr.size;
    mai.memoryTypeIndex = mem_idx;

    if (g_vk.alloc_mem(g_vk.device, &mai, NULL, &sh->target_mem) != MUD_VK_SUCCESS ||
        g_vk.bind_img_mem(g_vk.device, sh->target_img, sh->target_mem, 0) != MUD_VK_SUCCESS) {
        mud_vk_destroy_target(sh);
        return 0;
    }

    VkImageViewCreateInfo ivci;
    memset(&ivci, 0, sizeof(ivci));
    ivci.sType = MUD_VK_STYPE_IMAGE_VIEW_CREATE_INFO;
    ivci.image = sh->target_img;
    ivci.viewType = MUD_VK_IMAGE_VIEW_TYPE_2D;
    ivci.format = MUD_VK_FORMAT_R8G8B8A8_UNORM;
    ivci.subresourceRange.aspectMask = MUD_VK_IMAGE_ASPECT_COLOR_BIT;
    ivci.subresourceRange.levelCount = 1u;
    ivci.subresourceRange.layerCount = 1u;

    if (g_vk.create_image_view(g_vk.device, &ivci, NULL, &sh->target_view) != MUD_VK_SUCCESS) {
        mud_vk_destroy_target(sh);
        return 0;
    }

    VkFramebufferCreateInfo fbci;
    memset(&fbci, 0, sizeof(fbci));
    fbci.sType = MUD_VK_STYPE_FRAMEBUFFER_CREATE_INFO;
    fbci.renderPass = sh->render_pass;
    fbci.attachmentCount = 1u;
    fbci.pAttachments = &sh->target_view;
    fbci.width = width;
    fbci.height = height;
    fbci.layers = 1u;

    if (g_vk.create_framebuffer(g_vk.device, &fbci, NULL, &sh->framebuffer) != MUD_VK_SUCCESS) {
        mud_vk_destroy_target(sh);
        return 0;
    }

    const VkDeviceSize rb_bytes = (VkDeviceSize)width * (VkDeviceSize)height * 4ull;
    if (!mud_vk_buffer_create(
            &sh->readback_buf,
            rb_bytes,
            MUD_VK_BUFFER_USAGE_TRANSFER_DST_BIT,
            MUD_VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT,
            MUD_VK_MEMORY_PROPERTY_HOST_COHERENT_BIT | MUD_VK_MEMORY_PROPERTY_HOST_CACHED_BIT,
            1)) {
        mud_vk_destroy_target(sh);
        return 0;
    }

    sh->tex_w = width;
    sh->tex_h = height;
    return 1;
}

static void mud_vk_update_uniform_resources(MudVkShader* sh, const MudShaderUniforms* uniforms) {
    for (uint32_t r = 0; r < sh->resource_count; ++r) {
        MudVkResource* res = &sh->resources[r];
        if (res->kind != MUD_SHADER_RES_UNIFORM || !res->buf.mapped || !res->values || res->value_count == 0u) {
            continue;
        }
        uint32_t* dst = (uint32_t*)res->buf.mapped;
        const uint32_t max_words = res->bytes / 4u;
        const uint32_t n = res->value_count < max_words ? res->value_count : max_words;
        for (uint32_t i = 0; i < n; ++i) {
            const MudShaderUniformWord* w = &res->values[i];
            if (w->is_param) {
                float fv = (w->param_index < MUD_SHADER_MAX_PARAMS) ? uniforms->params[w->param_index] : 0.0f;
                uint32_t bits = 0;
                memcpy(&bits, &fv, sizeof(bits));
                dst[i] = bits;
            } else {
                dst[i] = w->bits;
            }
        }
        if (!res->buf.coherent) {
            VkMappedMemoryRange rng;
            memset(&rng, 0, sizeof(rng));
            rng.sType = MUD_VK_STYPE_MAPPED_MEMORY_RANGE;
            rng.memory = res->buf.memory;
            rng.offset = 0;
            rng.size = MUD_VK_WHOLE_SIZE;
            g_vk.flush_mem(g_vk.device, 1u, &rng);
        }
    }
}

static void mud_vk_shader_destroy_locked(MudVkShader* sh) {
    if (!sh) return;
    if (g_vk.device) {
        if (g_vk.device_wait_idle) g_vk.device_wait_idle(g_vk.device);
        mud_vk_destroy_target(sh);
        if (sh->fence != MUD_VK_NULL_ND) g_vk.destroy_fence(g_vk.device, sh->fence, NULL);
        if (sh->cmd_pool != MUD_VK_NULL_ND) g_vk.destroy_cmd_pool(g_vk.device, sh->cmd_pool, NULL);
        if (sh->kernels) {
            for (uint32_t i = 0; i < sh->kernel_count; ++i) {
                if (sh->kernels[i].pipeline != MUD_VK_NULL_ND) {
                    g_vk.destroy_pipeline(g_vk.device, sh->kernels[i].pipeline, NULL);
                }
            }
        }
        if (sh->gfx_pipeline != MUD_VK_NULL_ND) g_vk.destroy_pipeline(g_vk.device, sh->gfx_pipeline, NULL);
        if (sh->render_pass != MUD_VK_NULL_ND) g_vk.destroy_render_pass(g_vk.device, sh->render_pass, NULL);
        if (sh->desc_pool != MUD_VK_NULL_ND) g_vk.destroy_desc_pool(g_vk.device, sh->desc_pool, NULL);
        if (sh->pipe_layout != MUD_VK_NULL_ND) g_vk.destroy_pipe_layout(g_vk.device, sh->pipe_layout, NULL);
        if (sh->dsl != MUD_VK_NULL_ND) g_vk.destroy_dsl(g_vk.device, sh->dsl, NULL);
        if (sh->shader_mod != MUD_VK_NULL_ND) g_vk.destroy_shader_mod(g_vk.device, sh->shader_mod, NULL);
        mud_vk_buffer_destroy(&sh->uniform_buf);
        if (sh->resources) {
            for (uint32_t i = 0; i < sh->resource_count; ++i) {
                mud_vk_buffer_destroy(&sh->resources[i].buf);
                free(sh->resources[i].values);
            }
        }
    } else if (sh->resources) {
        for (uint32_t i = 0; i < sh->resource_count; ++i) {
            free(sh->resources[i].values);
        }
    }
    free(sh->resources);
    free(sh->kernels);
    free(sh->cpu_rgba);
    free(sh);
    mud_vk_release_context_locked();
}

/* --- Public API --- */

int32_t mud_vk_is_available(void) {
    mud_vk_lock();
    int32_t ok = mud_vk_acquire_context_locked();
    if (ok) mud_vk_release_context_locked();
    mud_vk_unlock();
    return ok;
}

MudVkShader* mud_vk_shader_create(const MudShaderDesc* desc) {
    if (!desc || !desc->spirv_words || desc->spirv_word_count < 5u) return NULL;
    if (desc->spirv_words[0] != 0x07230203u) return NULL;

    mud_vk_lock();
    if (!mud_vk_acquire_context_locked()) {
        mud_vk_unlock();
        return NULL;
    }

    MudVkShader* sh = (MudVkShader*)calloc(1, sizeof(MudVkShader));
    if (!sh) {
        mud_vk_release_context_locked();
        mud_vk_unlock();
        return NULL;
    }
    sh->needs_clear = 1;

    /* 1. Create SPIR-V shader module. */
    VkShaderModuleCreateInfo smci;
    memset(&smci, 0, sizeof(smci));
    smci.sType = MUD_VK_STYPE_SHADER_MODULE_CREATE_INFO;
    smci.codeSize = desc->spirv_word_count * sizeof(uint32_t);
    smci.pCode = desc->spirv_words;

    if (g_vk.create_shader_mod(g_vk.device, &smci, NULL, &sh->shader_mod) != MUD_VK_SUCCESS) {
        mud_vk_shader_destroy_locked(sh);
        mud_vk_unlock();
        return NULL;
    }

    /* 2. Allocate full 25,912-byte MUD storage uniform buffer (set=0, binding=0). */
    if (!mud_vk_buffer_create(
            &sh->uniform_buf,
            sizeof(MudShaderUniforms),
            MUD_VK_BUFFER_USAGE_STORAGE_BUFFER_BIT,
            MUD_VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT,
            MUD_VK_MEMORY_PROPERTY_HOST_COHERENT_BIT,
            1)) {
        mud_vk_shader_destroy_locked(sh);
        mud_vk_unlock();
        return NULL;
    }

    /* 3. Allocate declared @group(1) persistent storage buffers and uniform buffers. */
    uint32_t res_count = 0;
    for (uint32_t i = 0; i < desc->resource_count; ++i) {
        if (desc->resources[i].kind == MUD_SHADER_RES_BUFFER ||
            desc->resources[i].kind == MUD_SHADER_RES_UNIFORM) {
            res_count += 1u;
        }
    }
    if (res_count > 0u) {
        sh->resources = (MudVkResource*)calloc(res_count, sizeof(MudVkResource));
        if (!sh->resources) {
            mud_vk_shader_destroy_locked(sh);
            mud_vk_unlock();
            return NULL;
        }
        uint32_t ri = 0;
        for (uint32_t i = 0; i < desc->resource_count; ++i) {
            const MudShaderResourceDesc* src = &desc->resources[i];
            if (src->kind != MUD_SHADER_RES_BUFFER && src->kind != MUD_SHADER_RES_UNIFORM) continue;
            MudVkResource* dst = &sh->resources[ri++];
            dst->kind = src->kind;
            dst->vk_binding = src->vk_binding;
            dst->stages = src->stages;
            dst->bytes = src->bytes > 0u ? src->bytes : 16u;

            int32_t ok_buf = 0;
            if (src->kind == MUD_SHADER_RES_BUFFER) {
                /* Persistent storage buffer (device-local preferred, cleared via vkCmdFillBuffer). */
                ok_buf = mud_vk_buffer_create(
                    &dst->buf,
                    dst->bytes,
                    MUD_VK_BUFFER_USAGE_STORAGE_BUFFER_BIT | MUD_VK_BUFFER_USAGE_TRANSFER_DST_BIT | MUD_VK_BUFFER_USAGE_TRANSFER_SRC_BIT,
                    0u,
                    MUD_VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT,
                    0
                );
            } else {
                ok_buf = mud_vk_buffer_create(
                    &dst->buf,
                    dst->bytes,
                    MUD_VK_BUFFER_USAGE_UNIFORM_BUFFER_BIT,
                    MUD_VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT,
                    MUD_VK_MEMORY_PROPERTY_HOST_COHERENT_BIT,
                    1
                );
            }
            if (!ok_buf) {
                sh->resource_count = ri;
                mud_vk_shader_destroy_locked(sh);
                mud_vk_unlock();
                return NULL;
            }
            if (src->values && src->value_count > 0u) {
                dst->values = (MudShaderUniformWord*)malloc(src->value_count * sizeof(MudShaderUniformWord));
                if (!dst->values) {
                    sh->resource_count = ri;
                    mud_vk_shader_destroy_locked(sh);
                    mud_vk_unlock();
                    return NULL;
                }
                memcpy(dst->values, src->values, src->value_count * sizeof(MudShaderUniformWord));
                dst->value_count = src->value_count;
            }
        }
        sh->resource_count = ri;
    }

    /* 4. Descriptor set layout (set 0: binding 0 = MUD storage buffer, plus resources at vk_binding). */
    const uint32_t total_bindings = 1u + sh->resource_count;
    VkDescriptorSetLayoutBinding* bindings =
        (VkDescriptorSetLayoutBinding*)calloc(total_bindings, sizeof(VkDescriptorSetLayoutBinding));
    if (!bindings) {
        mud_vk_shader_destroy_locked(sh);
        mud_vk_unlock();
        return NULL;
    }
    bindings[0].binding = 0u;
    bindings[0].descriptorType = MUD_VK_DESCRIPTOR_TYPE_STORAGE_BUFFER;
    bindings[0].descriptorCount = 1u;
    bindings[0].stageFlags = MUD_VK_SHADER_STAGE_VERTEX_BIT | MUD_VK_SHADER_STAGE_FRAGMENT_BIT | MUD_VK_SHADER_STAGE_COMPUTE_BIT;

    uint32_t storage_cnt = 1u;
    uint32_t uniform_cnt = 0u;
    for (uint32_t i = 0; i < sh->resource_count; ++i) {
        const MudVkResource* r = &sh->resources[i];
        bindings[1u + i].binding = r->vk_binding;
        if (r->kind == MUD_SHADER_RES_UNIFORM) {
            bindings[1u + i].descriptorType = MUD_VK_DESCRIPTOR_TYPE_UNIFORM_BUFFER;
            uniform_cnt += 1u;
        } else {
            bindings[1u + i].descriptorType = MUD_VK_DESCRIPTOR_TYPE_STORAGE_BUFFER;
            storage_cnt += 1u;
        }
        bindings[1u + i].descriptorCount = 1u;
        bindings[1u + i].stageFlags = MUD_VK_SHADER_STAGE_FRAGMENT_BIT | MUD_VK_SHADER_STAGE_COMPUTE_BIT;
    }

    VkDescriptorSetLayoutCreateInfo dslci;
    memset(&dslci, 0, sizeof(dslci));
    dslci.sType = MUD_VK_STYPE_DESCRIPTOR_SET_LAYOUT_CREATE_INFO;
    dslci.bindingCount = total_bindings;
    dslci.pBindings = bindings;

    VkResult res = g_vk.create_dsl(g_vk.device, &dslci, NULL, &sh->dsl);
    free(bindings);
    if (res != MUD_VK_SUCCESS) {
        mud_vk_shader_destroy_locked(sh);
        mud_vk_unlock();
        return NULL;
    }

    VkPipelineLayoutCreateInfo plci;
    memset(&plci, 0, sizeof(plci));
    plci.sType = MUD_VK_STYPE_PIPELINE_LAYOUT_CREATE_INFO;
    plci.setLayoutCount = 1u;
    plci.pSetLayouts = &sh->dsl;
    if (g_vk.create_pipe_layout(g_vk.device, &plci, NULL, &sh->pipe_layout) != MUD_VK_SUCCESS) {
        mud_vk_shader_destroy_locked(sh);
        mud_vk_unlock();
        return NULL;
    }

    /* 5. Descriptor pool + descriptor set + descriptor writes. */
    VkDescriptorPoolSize pool_sizes[2];
    uint32_t pool_size_count = 0u;
    pool_sizes[pool_size_count].type = MUD_VK_DESCRIPTOR_TYPE_STORAGE_BUFFER;
    pool_sizes[pool_size_count].descriptorCount = storage_cnt;
    pool_size_count += 1u;
    if (uniform_cnt > 0u) {
        pool_sizes[pool_size_count].type = MUD_VK_DESCRIPTOR_TYPE_UNIFORM_BUFFER;
        pool_sizes[pool_size_count].descriptorCount = uniform_cnt;
        pool_size_count += 1u;
    }

    VkDescriptorPoolCreateInfo dpci;
    memset(&dpci, 0, sizeof(dpci));
    dpci.sType = MUD_VK_STYPE_DESCRIPTOR_POOL_CREATE_INFO;
    dpci.maxSets = 1u;
    dpci.poolSizeCount = pool_size_count;
    dpci.pPoolSizes = pool_sizes;
    if (g_vk.create_desc_pool(g_vk.device, &dpci, NULL, &sh->desc_pool) != MUD_VK_SUCCESS) {
        mud_vk_shader_destroy_locked(sh);
        mud_vk_unlock();
        return NULL;
    }

    VkDescriptorSetAllocateInfo dsai;
    memset(&dsai, 0, sizeof(dsai));
    dsai.sType = MUD_VK_STYPE_DESCRIPTOR_SET_ALLOCATE_INFO;
    dsai.descriptorPool = sh->desc_pool;
    dsai.descriptorSetCount = 1u;
    dsai.pSetLayouts = &sh->dsl;
    if (g_vk.alloc_desc_sets(g_vk.device, &dsai, &sh->desc_set) != MUD_VK_SUCCESS) {
        mud_vk_shader_destroy_locked(sh);
        mud_vk_unlock();
        return NULL;
    }

    VkDescriptorBufferInfo* dbis = (VkDescriptorBufferInfo*)calloc(total_bindings, sizeof(VkDescriptorBufferInfo));
    VkWriteDescriptorSet* writes = (VkWriteDescriptorSet*)calloc(total_bindings, sizeof(VkWriteDescriptorSet));
    if (!dbis || !writes) {
        free(dbis);
        free(writes);
        mud_vk_shader_destroy_locked(sh);
        mud_vk_unlock();
        return NULL;
    }

    dbis[0].buffer = sh->uniform_buf.buffer;
    dbis[0].offset = 0;
    dbis[0].range = sizeof(MudShaderUniforms);
    writes[0].sType = MUD_VK_STYPE_WRITE_DESCRIPTOR_SET;
    writes[0].dstSet = sh->desc_set;
    writes[0].dstBinding = 0u;
    writes[0].descriptorCount = 1u;
    writes[0].descriptorType = MUD_VK_DESCRIPTOR_TYPE_STORAGE_BUFFER;
    writes[0].pBufferInfo = &dbis[0];

    for (uint32_t i = 0; i < sh->resource_count; ++i) {
        const MudVkResource* r = &sh->resources[i];
        dbis[1u + i].buffer = r->buf.buffer;
        dbis[1u + i].offset = 0;
        dbis[1u + i].range = r->buf.size;
        writes[1u + i].sType = MUD_VK_STYPE_WRITE_DESCRIPTOR_SET;
        writes[1u + i].dstSet = sh->desc_set;
        writes[1u + i].dstBinding = r->vk_binding;
        writes[1u + i].descriptorCount = 1u;
        writes[1u + i].descriptorType = (r->kind == MUD_SHADER_RES_UNIFORM)
            ? MUD_VK_DESCRIPTOR_TYPE_UNIFORM_BUFFER
            : MUD_VK_DESCRIPTOR_TYPE_STORAGE_BUFFER;
        writes[1u + i].pBufferInfo = &dbis[1u + i];
    }
    g_vk.update_desc_sets(g_vk.device, total_bindings, writes, 0u, NULL);
    free(dbis);
    free(writes);

    /* 6. Offscreen RGBA8_UNORM RenderPass (UNDEFINED -> COLOR_ATTACHMENT -> TRANSFER_SRC). */
    VkAttachmentDescription att;
    memset(&att, 0, sizeof(att));
    att.format = MUD_VK_FORMAT_R8G8B8A8_UNORM;
    att.samples = MUD_VK_SAMPLE_COUNT_1_BIT;
    att.loadOp = MUD_VK_ATTACHMENT_LOAD_OP_CLEAR;
    att.storeOp = MUD_VK_ATTACHMENT_STORE_OP_STORE;
    att.stencilLoadOp = MUD_VK_ATTACHMENT_LOAD_OP_DONT_CARE;
    att.stencilStoreOp = MUD_VK_ATTACHMENT_STORE_OP_DONT_CARE;
    att.initialLayout = MUD_VK_IMAGE_LAYOUT_UNDEFINED;
    att.finalLayout = MUD_VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL;

    VkAttachmentReference color_ref;
    color_ref.attachment = 0u;
    color_ref.layout = MUD_VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL;

    VkSubpassDescription subpass;
    memset(&subpass, 0, sizeof(subpass));
    subpass.pipelineBindPoint = MUD_VK_PIPELINE_BIND_POINT_GRAPHICS;
    subpass.colorAttachmentCount = 1u;
    subpass.pColorAttachments = &color_ref;

    VkSubpassDependency deps[2];
    memset(deps, 0, sizeof(deps));
    deps[0].srcSubpass = MUD_VK_SUBPASS_EXTERNAL;
    deps[0].dstSubpass = 0u;
    deps[0].srcStageMask = MUD_VK_PIPELINE_STAGE_COMPUTE_SHADER_BIT | MUD_VK_PIPELINE_STAGE_TRANSFER_BIT;
    deps[0].dstStageMask = MUD_VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT;
    deps[0].srcAccessMask = MUD_VK_ACCESS_SHADER_WRITE_BIT | MUD_VK_ACCESS_TRANSFER_READ_BIT;
    deps[0].dstAccessMask = MUD_VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT;

    deps[1].srcSubpass = 0u;
    deps[1].dstSubpass = MUD_VK_SUBPASS_EXTERNAL;
    deps[1].srcStageMask = MUD_VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT;
    deps[1].dstStageMask = MUD_VK_PIPELINE_STAGE_TRANSFER_BIT;
    deps[1].srcAccessMask = MUD_VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT;
    deps[1].dstAccessMask = MUD_VK_ACCESS_TRANSFER_READ_BIT;

    VkRenderPassCreateInfo rpci;
    memset(&rpci, 0, sizeof(rpci));
    rpci.sType = MUD_VK_STYPE_RENDER_PASS_CREATE_INFO;
    rpci.attachmentCount = 1u;
    rpci.pAttachments = &att;
    rpci.subpassCount = 1u;
    rpci.pSubpasses = &subpass;
    rpci.dependencyCount = 2u;
    rpci.pDependencies = deps;

    if (g_vk.create_render_pass(g_vk.device, &rpci, NULL, &sh->render_pass) != MUD_VK_SUCCESS) {
        mud_vk_shader_destroy_locked(sh);
        mud_vk_unlock();
        return NULL;
    }

    /* 7. Graphics pipeline (fullscreen triangle mudVertex -> mudFragment). */
    VkPipelineShaderStageCreateInfo stages[2];
    memset(stages, 0, sizeof(stages));
    stages[0].sType = MUD_VK_STYPE_PIPELINE_SHADER_STAGE_CREATE_INFO;
    stages[0].stage = MUD_VK_SHADER_STAGE_VERTEX_BIT;
    stages[0].module = sh->shader_mod;
    stages[0].pName = "mudVertex";

    stages[1].sType = MUD_VK_STYPE_PIPELINE_SHADER_STAGE_CREATE_INFO;
    stages[1].stage = MUD_VK_SHADER_STAGE_FRAGMENT_BIT;
    stages[1].module = sh->shader_mod;
    stages[1].pName = "mudFragment";

    VkPipelineVertexInputStateCreateInfo vi;
    memset(&vi, 0, sizeof(vi));
    vi.sType = MUD_VK_STYPE_PIPELINE_VERTEX_INPUT_STATE_CREATE_INFO;

    VkPipelineInputAssemblyStateCreateInfo ia;
    memset(&ia, 0, sizeof(ia));
    ia.sType = MUD_VK_STYPE_PIPELINE_INPUT_ASSEMBLY_STATE_CREATE_INFO;
    ia.topology = MUD_VK_PRIMITIVE_TOPOLOGY_TRIANGLE_LIST;

    VkPipelineViewportStateCreateInfo vp;
    memset(&vp, 0, sizeof(vp));
    vp.sType = MUD_VK_STYPE_PIPELINE_VIEWPORT_STATE_CREATE_INFO;
    vp.viewportCount = 1u;
    vp.scissorCount = 1u;

    VkPipelineRasterizationStateCreateInfo rs;
    memset(&rs, 0, sizeof(rs));
    rs.sType = MUD_VK_STYPE_PIPELINE_RASTERIZATION_STATE_CREATE_INFO;
    rs.polygonMode = MUD_VK_POLYGON_MODE_FILL;
    rs.cullMode = MUD_VK_CULL_MODE_NONE;
    rs.frontFace = MUD_VK_FRONT_FACE_COUNTER_CLOCKWISE;
    rs.lineWidth = 1.0f;

    VkPipelineMultisampleStateCreateInfo ms;
    memset(&ms, 0, sizeof(ms));
    ms.sType = MUD_VK_STYPE_PIPELINE_MULTISAMPLE_STATE_CREATE_INFO;
    ms.rasterizationSamples = MUD_VK_SAMPLE_COUNT_1_BIT;

    VkPipelineColorBlendAttachmentState cba;
    memset(&cba, 0, sizeof(cba));
    cba.blendEnable = MUD_VK_FALSE;
    cba.colorWriteMask = MUD_VK_COLOR_COMPONENT_RGBA;

    VkPipelineColorBlendStateCreateInfo cb;
    memset(&cb, 0, sizeof(cb));
    cb.sType = MUD_VK_STYPE_PIPELINE_COLOR_BLEND_STATE_CREATE_INFO;
    cb.attachmentCount = 1u;
    cb.pAttachments = &cba;

    VkDynamicState dyn_states[2] = { MUD_VK_DYNAMIC_STATE_VIEWPORT, MUD_VK_DYNAMIC_STATE_SCISSOR };
    VkPipelineDynamicStateCreateInfo dyn;
    memset(&dyn, 0, sizeof(dyn));
    dyn.sType = MUD_VK_STYPE_PIPELINE_DYNAMIC_STATE_CREATE_INFO;
    dyn.dynamicStateCount = 2u;
    dyn.pDynamicStates = dyn_states;

    VkGraphicsPipelineCreateInfo gpci;
    memset(&gpci, 0, sizeof(gpci));
    gpci.sType = MUD_VK_STYPE_GRAPHICS_PIPELINE_CREATE_INFO;
    gpci.stageCount = 2u;
    gpci.pStages = stages;
    gpci.pVertexInputState = &vi;
    gpci.pInputAssemblyState = &ia;
    gpci.pViewportState = &vp;
    gpci.pRasterizationState = &rs;
    gpci.pMultisampleState = &ms;
    gpci.pColorBlendState = &cb;
    gpci.pDynamicState = &dyn;
    gpci.layout = sh->pipe_layout;
    gpci.renderPass = sh->render_pass;
    gpci.subpass = 0u;
    gpci.basePipelineIndex = -1;

    if (g_vk.create_gfx_pipes(g_vk.device, MUD_VK_NULL_ND, 1u, &gpci, NULL, &sh->gfx_pipeline) != MUD_VK_SUCCESS) {
        mud_vk_shader_destroy_locked(sh);
        mud_vk_unlock();
        return NULL;
    }

    /* 8. Compute pipelines declared in editor.json gpu.kernels[]. */
    if (desc->kernels && desc->kernel_count > 0u) {
        sh->kernels = (MudVkKernel*)calloc(desc->kernel_count, sizeof(MudVkKernel));
        if (!sh->kernels) {
            mud_vk_shader_destroy_locked(sh);
            mud_vk_unlock();
            return NULL;
        }
        sh->kernel_count = desc->kernel_count;
        for (uint32_t i = 0; i < desc->kernel_count; ++i) {
            const MudShaderKernelDesc* k = &desc->kernels[i];
            if (!k->entry_name || !k->entry_name[0]) {
                mud_vk_shader_destroy_locked(sh);
                mud_vk_unlock();
                return NULL;
            }
            VkComputePipelineCreateInfo cpci;
            memset(&cpci, 0, sizeof(cpci));
            cpci.sType = MUD_VK_STYPE_COMPUTE_PIPELINE_CREATE_INFO;
            cpci.stage.sType = MUD_VK_STYPE_PIPELINE_SHADER_STAGE_CREATE_INFO;
            cpci.stage.stage = MUD_VK_SHADER_STAGE_COMPUTE_BIT;
            cpci.stage.module = sh->shader_mod;
            cpci.stage.pName = k->entry_name;
            cpci.layout = sh->pipe_layout;
            cpci.basePipelineIndex = -1;

            if (g_vk.create_comp_pipes(g_vk.device, MUD_VK_NULL_ND, 1u, &cpci, NULL, &sh->kernels[i].pipeline) != MUD_VK_SUCCESS) {
                mud_vk_shader_destroy_locked(sh);
                mud_vk_unlock();
                return NULL;
            }
            for (int d = 0; d < 3; ++d) {
                sh->kernels[i].groups[d] = k->groups[d] > 0u ? k->groups[d] : 1u;
            }
        }
    }

    /* 9. Command pool, command buffer, and completion fence. */
    VkCommandPoolCreateInfo cmdpci;
    memset(&cmdpci, 0, sizeof(cmdpci));
    cmdpci.sType = MUD_VK_STYPE_COMMAND_POOL_CREATE_INFO;
    cmdpci.flags = MUD_VK_COMMAND_POOL_CREATE_RESET_BIT;
    cmdpci.queueFamilyIndex = g_vk.queue_family;
    if (g_vk.create_cmd_pool(g_vk.device, &cmdpci, NULL, &sh->cmd_pool) != MUD_VK_SUCCESS) {
        mud_vk_shader_destroy_locked(sh);
        mud_vk_unlock();
        return NULL;
    }

    VkCommandBufferAllocateInfo cbai;
    memset(&cbai, 0, sizeof(cbai));
    cbai.sType = MUD_VK_STYPE_COMMAND_BUFFER_ALLOCATE_INFO;
    cbai.commandPool = sh->cmd_pool;
    cbai.level = MUD_VK_COMMAND_BUFFER_LEVEL_PRIMARY;
    cbai.commandBufferCount = 1u;
    if (g_vk.alloc_cmd_bufs(g_vk.device, &cbai, &sh->cmd_buf) != MUD_VK_SUCCESS) {
        mud_vk_shader_destroy_locked(sh);
        mud_vk_unlock();
        return NULL;
    }

    VkFenceCreateInfo fci;
    memset(&fci, 0, sizeof(fci));
    fci.sType = MUD_VK_STYPE_FENCE_CREATE_INFO;
    if (g_vk.create_fence(g_vk.device, &fci, NULL, &sh->fence) != MUD_VK_SUCCESS) {
        mud_vk_shader_destroy_locked(sh);
        mud_vk_unlock();
        return NULL;
    }

    mud_vk_unlock();
    return sh;
}

void mud_vk_shader_destroy(MudVkShader* shader) {
    if (!shader) return;
    mud_vk_lock();
    mud_vk_shader_destroy_locked(shader);
    mud_vk_unlock();
}

void mud_vk_shader_reset(MudVkShader* shader) {
    if (!shader) return;
    mud_vk_lock();
    shader->needs_clear = 1;
    mud_vk_unlock();
}

int32_t mud_vk_shader_render_rgba(
    MudVkShader*             shader,
    uint32_t                 width,
    uint32_t                 height,
    const MudShaderUniforms* uniforms,
    uint8_t*                 out_rgba,
    size_t                   out_cap
) {
    if (!shader || !uniforms || !out_rgba || width == 0u || height == 0u) return 0;
    const size_t frame_bytes = (size_t)width * (size_t)height * 4u;
    if (out_cap < frame_bytes) return 0;

    mud_vk_lock();
    if (!g_vk.device || !mud_vk_ensure_target(shader, width, height)) {
        mud_vk_unlock();
        return 0;
    }

    /* 1. Upload full 25,912-byte MUD uniform buffer (normalized u.params[] + u.custom[64]). */
    MudShaderUniforms* dst_u = (MudShaderUniforms*)shader->uniform_buf.mapped;
    memcpy(dst_u, uniforms, sizeof(MudShaderUniforms));
    if (dst_u->resolution[0] <= 0.0f) dst_u->resolution[0] = (float)width;
    if (dst_u->resolution[1] <= 0.0f) dst_u->resolution[1] = (float)height;
    if (dst_u->rate <= 0.0f) dst_u->rate = 48000.0f;

    if (!shader->uniform_buf.coherent) {
        VkMappedMemoryRange rng;
        memset(&rng, 0, sizeof(rng));
        rng.sType = MUD_VK_STYPE_MAPPED_MEMORY_RANGE;
        rng.memory = shader->uniform_buf.memory;
        rng.offset = 0;
        rng.size = MUD_VK_WHOLE_SIZE;
        g_vk.flush_mem(g_vk.device, 1u, &rng);
    }

    mud_vk_update_uniform_resources(shader, dst_u);

    /* 2. Record command buffer: optional zero-init -> @compute passes -> fragment render -> readback. */
    if (g_vk.reset_fences(g_vk.device, 1u, &shader->fence) != MUD_VK_SUCCESS ||
        g_vk.reset_cmd_buf(shader->cmd_buf, 0u) != MUD_VK_SUCCESS) {
        mud_vk_unlock();
        return 0;
    }

    VkCommandBufferBeginInfo cbbi;
    memset(&cbbi, 0, sizeof(cbbi));
    cbbi.sType = MUD_VK_STYPE_COMMAND_BUFFER_BEGIN_INFO;
    cbbi.flags = MUD_VK_COMMAND_BUFFER_USAGE_ONE_TIME;
    if (g_vk.begin_cmd_buf(shader->cmd_buf, &cbbi) != MUD_VK_SUCCESS) {
        mud_vk_unlock();
        return 0;
    }

    if (shader->needs_clear) {
        int32_t cleared_any = 0;
        for (uint32_t i = 0; i < shader->resource_count; ++i) {
            if (shader->resources[i].kind == MUD_SHADER_RES_BUFFER) {
                g_vk.cmd_fill_buf(shader->cmd_buf, shader->resources[i].buf.buffer, 0, shader->resources[i].buf.size, 0u);
                cleared_any = 1;
            }
        }
        if (cleared_any) {
            VkMemoryBarrier mb;
            memset(&mb, 0, sizeof(mb));
            mb.sType = MUD_VK_STYPE_MEMORY_BARRIER;
            mb.srcAccessMask = MUD_VK_ACCESS_TRANSFER_WRITE_BIT;
            mb.dstAccessMask = MUD_VK_ACCESS_SHADER_READ_BIT | MUD_VK_ACCESS_SHADER_WRITE_BIT;
            g_vk.cmd_barrier(
                shader->cmd_buf,
                MUD_VK_PIPELINE_STAGE_TRANSFER_BIT,
                MUD_VK_PIPELINE_STAGE_COMPUTE_SHADER_BIT | MUD_VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT,
                0u, 1u, &mb, 0u, NULL, 0u, NULL
            );
        }
        shader->needs_clear = 0;
    }

    if (shader->kernel_count > 0u) {
        for (uint32_t i = 0; i < shader->kernel_count; ++i) {
            const MudVkKernel* k = &shader->kernels[i];
            g_vk.cmd_bind_pipe(shader->cmd_buf, MUD_VK_PIPELINE_BIND_POINT_COMPUTE, k->pipeline);
            g_vk.cmd_bind_desc(
                shader->cmd_buf, MUD_VK_PIPELINE_BIND_POINT_COMPUTE,
                shader->pipe_layout, 0u, 1u, &shader->desc_set, 0u, NULL
            );
            g_vk.cmd_dispatch(shader->cmd_buf, k->groups[0], k->groups[1], k->groups[2]);

            VkMemoryBarrier mb;
            memset(&mb, 0, sizeof(mb));
            mb.sType = MUD_VK_STYPE_MEMORY_BARRIER;
            mb.srcAccessMask = MUD_VK_ACCESS_SHADER_WRITE_BIT;
            if (i + 1u < shader->kernel_count) {
                mb.dstAccessMask = MUD_VK_ACCESS_SHADER_READ_BIT | MUD_VK_ACCESS_SHADER_WRITE_BIT;
                g_vk.cmd_barrier(
                    shader->cmd_buf,
                    MUD_VK_PIPELINE_STAGE_COMPUTE_SHADER_BIT,
                    MUD_VK_PIPELINE_STAGE_COMPUTE_SHADER_BIT,
                    0u, 1u, &mb, 0u, NULL, 0u, NULL
                );
            } else {
                mb.dstAccessMask = MUD_VK_ACCESS_SHADER_READ_BIT;
                g_vk.cmd_barrier(
                    shader->cmd_buf,
                    MUD_VK_PIPELINE_STAGE_COMPUTE_SHADER_BIT,
                    MUD_VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT,
                    0u, 1u, &mb, 0u, NULL, 0u, NULL
                );
            }
        }
    }

    VkClearValue clear_val;
    memset(&clear_val, 0, sizeof(clear_val));
    VkRenderPassBeginInfo rpbi;
    memset(&rpbi, 0, sizeof(rpbi));
    rpbi.sType = MUD_VK_STYPE_RENDER_PASS_BEGIN_INFO;
    rpbi.renderPass = shader->render_pass;
    rpbi.framebuffer = shader->framebuffer;
    rpbi.renderArea.extent.width = width;
    rpbi.renderArea.extent.height = height;
    rpbi.clearValueCount = 1u;
    rpbi.pClearValues = &clear_val;

    g_vk.cmd_begin_rp(shader->cmd_buf, &rpbi, 0u);
    g_vk.cmd_bind_pipe(shader->cmd_buf, MUD_VK_PIPELINE_BIND_POINT_GRAPHICS, shader->gfx_pipeline);
    g_vk.cmd_bind_desc(
        shader->cmd_buf, MUD_VK_PIPELINE_BIND_POINT_GRAPHICS,
        shader->pipe_layout, 0u, 1u, &shader->desc_set, 0u, NULL
    );

    VkViewport vp;
    vp.x = 0.0f;
    vp.y = 0.0f;
    vp.width = (float)width;
    vp.height = (float)height;
    vp.minDepth = 0.0f;
    vp.maxDepth = 1.0f;
    g_vk.cmd_set_vp(shader->cmd_buf, 0u, 1u, &vp);

    VkRect2D sc;
    sc.offset.x = 0;
    sc.offset.y = 0;
    sc.extent.width = width;
    sc.extent.height = height;
    g_vk.cmd_set_scissor(shader->cmd_buf, 0u, 1u, &sc);

    g_vk.cmd_draw(shader->cmd_buf, 3u, 1u, 0u, 0u);
    g_vk.cmd_end_rp(shader->cmd_buf);

    VkBufferImageCopy region;
    memset(&region, 0, sizeof(region));
    region.imageSubresource.aspectMask = MUD_VK_IMAGE_ASPECT_COLOR_BIT;
    region.imageSubresource.layerCount = 1u;
    region.imageExtent.width = width;
    region.imageExtent.height = height;
    region.imageExtent.depth = 1u;

    g_vk.cmd_copy_img_to_buf(
        shader->cmd_buf,
        shader->target_img,
        MUD_VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,
        shader->readback_buf.buffer,
        1u,
        &region
    );

    VkMemoryBarrier rb_mb;
    memset(&rb_mb, 0, sizeof(rb_mb));
    rb_mb.sType = MUD_VK_STYPE_MEMORY_BARRIER;
    rb_mb.srcAccessMask = MUD_VK_ACCESS_TRANSFER_WRITE_BIT;
    rb_mb.dstAccessMask = MUD_VK_ACCESS_HOST_READ_BIT;
    g_vk.cmd_barrier(
        shader->cmd_buf,
        MUD_VK_PIPELINE_STAGE_TRANSFER_BIT,
        MUD_VK_PIPELINE_STAGE_HOST_BIT,
        0u, 1u, &rb_mb, 0u, NULL, 0u, NULL
    );

    if (g_vk.end_cmd_buf(shader->cmd_buf) != MUD_VK_SUCCESS) {
        mud_vk_unlock();
        return 0;
    }

    VkSubmitInfo si;
    memset(&si, 0, sizeof(si));
    si.sType = MUD_VK_STYPE_SUBMIT_INFO;
    si.commandBufferCount = 1u;
    si.pCommandBuffers = &shader->cmd_buf;

    if (g_vk.queue_submit(g_vk.queue, 1u, &si, shader->fence) != MUD_VK_SUCCESS) {
        mud_vk_unlock();
        return 0;
    }
    if (g_vk.wait_fences(g_vk.device, 1u, &shader->fence, MUD_VK_TRUE, 5000000000ull) != MUD_VK_SUCCESS) {
        mud_vk_unlock();
        return 0;
    }

    if (!shader->readback_buf.coherent) {
        VkMappedMemoryRange rng;
        memset(&rng, 0, sizeof(rng));
        rng.sType = MUD_VK_STYPE_MAPPED_MEMORY_RANGE;
        rng.memory = shader->readback_buf.memory;
        rng.offset = 0;
        rng.size = MUD_VK_WHOLE_SIZE;
        g_vk.inval_mem(g_vk.device, 1u, &rng);
    }

    memcpy(out_rgba, shader->readback_buf.mapped, frame_bytes);
    mud_vk_unlock();
    return 1;
}

int32_t mud_vk_shader_render_to_view(
    MudVkShader*             shader,
    MudPlatformView*         view,
    uint32_t                 shader_index,
    uint32_t                 width,
    uint32_t                 height,
    const MudShaderUniforms* uniforms
) {
    if (!shader || !view || !uniforms || width == 0u || height == 0u) return 0;
    const size_t frame_bytes = (size_t)width * (size_t)height * 4u;
    if (frame_bytes > shader->cpu_rgba_cap) {
        uint8_t* grown = (uint8_t*)realloc(shader->cpu_rgba, frame_bytes);
        if (!grown) return 0;
        shader->cpu_rgba = grown;
        shader->cpu_rgba_cap = frame_bytes;
    }
    if (!mud_vk_shader_render_rgba(shader, width, height, uniforms, shader->cpu_rgba, shader->cpu_rgba_cap)) {
        return 0;
    }
    return mud_platform_view_push_shader_frame(
        view, shader_index,
        shader->cpu_rgba, frame_bytes,
        width, height, MUD_UI_PIXEL_FORMAT_RGBA8_PREMUL
    );
}
