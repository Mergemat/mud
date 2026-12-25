#pragma once
#include "ShaderPlan.hpp"
#include <vulkan/vulkan.h>
#include <charconv>
#include <cstring>
#include <memory>
#include <mutex>
#include <string>
#include <vector>

// Vulkan 1.1, no window surface or swapchain. All driver calls, including
// startup and readback, happen on the layer's worker. One request at a time
// keeps the work bounded when a GPU is slower than the editor refresh.
namespace mud::host::shader {

class VulkanPass final {
    // A published image may outlive its render targets during a resize.
    struct Driver {
        VkInstance instance {};
        VkDevice device {};
        VkPhysicalDevice gpu {};
        VkPhysicalDeviceLimits limits {};
        VkQueue queue {};
        VkPipelineCache pipelines {};
        std::mutex submit;
        uint32_t family = 0;
        bool compute = false;
        ~Driver() {
            if (pipelines) vkDestroyPipelineCache(device,pipelines,nullptr);
            if (device) vkDestroyDevice(device,nullptr);
            if (instance) vkDestroyInstance(instance,nullptr);
        }
    };
    std::shared_ptr<Driver> driver;
    VkPhysicalDevice gpu {};
    VkDevice device {};
    VkFence done {};
    VkCommandPool commands {};
    VkCommandBuffer frames[2] {};
    VkShaderModule module {};
    VkDescriptorSetLayout layout {};
    VkDescriptorPool descriptors {};
    VkPipelineLayout pipelineLayout {};
    VkSampler sampler {};
    struct Pipeline {
        VkRenderPass pass {};
        VkPipeline handle {};
    };
    Pipeline display, intermediate;

    struct Buffer {
        VkBuffer buffer {};
        VkDeviceMemory memory {};
        void* mapped {};
    };
    struct Texture {
        VkImage image {};
        VkDeviceMemory memory {};
        VkImageView view {};
        VkFramebuffer framebuffer {};
        bool mapped = false;
    };
    struct Stage {
        VkDescriptorSet sets[2] {};
    };
    Plan plan;
    VkPhysicalDeviceLimits limits {};
    std::vector<Buffer> buffers;
    std::vector<Texture> textures;
    std::vector<VkPipeline> kernels;
    uint32_t stride = 0;
    Buffer data, metadata;
    VkPipelineStageFlags storageStages = 0;
    struct Surface {
        std::shared_ptr<Driver> owner;
        Buffer pixels;
        Texture target;
        uint8_t* bytes = nullptr;
        int stride = 0;
        ~Surface() {
            auto d = owner->device;
            if (pixels.mapped) vkUnmapMemory(d, pixels.memory);
            vkDestroyBuffer(d,pixels.buffer,nullptr);
            vkFreeMemory(d,pixels.memory,nullptr);
            if (target.mapped) vkUnmapMemory(d,target.memory);
            vkDestroyFramebuffer(d,target.framebuffer,nullptr);
            vkDestroyImageView(d,target.view,nullptr);
            vkDestroyImage(d,target.image,nullptr);
            vkFreeMemory(d,target.memory,nullptr);
        }
    };
    std::shared_ptr<Surface> surfaces[2];
    bool direct = false;
    Texture asset;
    std::vector<Texture> layers;
    std::vector<Stage> stages;
    VkExtent2D size {};
    uint32_t passes = 1, frame = 0;
    double lastTime = 0;
    static constexpr auto format = VK_FORMAT_B8G8R8A8_UNORM;
    static constexpr auto half = VK_FORMAT_R16G16B16A16_SFLOAT;
    static constexpr auto rgba = VK_FORMAT_R8G8B8A8_UNORM;
    static constexpr VkImageSubresourceRange colourRange {VK_IMAGE_ASPECT_COLOR_BIT, 0, 1, 0, 1};

    bool allocate(VkMemoryRequirements req, VkMemoryPropertyFlags flags, VkDeviceMemory& out) {
        VkPhysicalDeviceMemoryProperties mem;
        vkGetPhysicalDeviceMemoryProperties(gpu, &mem);
        for (uint32_t i = 0; i < mem.memoryTypeCount; ++i) {
            if (!(req.memoryTypeBits & (1u << i)) || (mem.memoryTypes[i].propertyFlags & flags) != flags)
                continue;
            VkMemoryAllocateInfo alloc {VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO};
            alloc.memoryTypeIndex = i;
            alloc.allocationSize = req.size;
            return vkAllocateMemory(device, &alloc, nullptr, &out) == VK_SUCCESS;
        }
        return false;
    }

    bool buffer(Buffer& b, size_t bytes, VkBufferUsageFlags usage) {
        VkBufferCreateInfo info {VK_STRUCTURE_TYPE_BUFFER_CREATE_INFO};
        info.size = bytes;
        info.usage = usage;
        if (vkCreateBuffer(device, &info, nullptr, &b.buffer)) return false;
        VkMemoryRequirements req;
        vkGetBufferMemoryRequirements(device, b.buffer, &req);
        if (usage & VK_BUFFER_USAGE_TRANSFER_DST_BIT && usage & VK_BUFFER_USAGE_STORAGE_BUFFER_BIT)
            return allocate(req, VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT, b.memory)
                && !vkBindBufferMemory(device, b.buffer, b.memory, 0);
        constexpr auto host = VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT;
        return ((usage == VK_BUFFER_USAGE_TRANSFER_DST_BIT && allocate(req, host | VK_MEMORY_PROPERTY_HOST_CACHED_BIT, b.memory))
                || allocate(req, host, b.memory))
            && !vkBindBufferMemory(device, b.buffer, b.memory, 0)
            && !vkMapMemory(device, b.memory, 0, bytes, 0, &b.mapped);
    }
    void release(Buffer& b) {
        if (b.mapped) vkUnmapMemory(device, b.memory);
        vkDestroyBuffer(device, b.buffer, nullptr);
        vkFreeMemory(device, b.memory, nullptr);
        b = {};
    }

    void release(Texture& t) {
        vkDestroyFramebuffer(device, t.framebuffer, nullptr);
        vkDestroyImageView(device, t.view, nullptr);
        vkDestroyImage(device, t.image, nullptr);
        vkFreeMemory(device, t.memory, nullptr);
        t = {};
    }

    void resetTarget() {
        for (auto& surface : surfaces) surface.reset();
        for (auto& layer : layers) release(layer);
        size = {};
    }

    bool texture(Texture& t, VkExtent2D dimensions, VkFormat type, VkImageUsageFlags usage,
                 VkRenderPass pass = VK_NULL_HANDLE, bool linear = false) {
        VkImageCreateInfo image {VK_STRUCTURE_TYPE_IMAGE_CREATE_INFO};
        image.imageType = VK_IMAGE_TYPE_2D;
        image.format = type;
        image.extent = {dimensions.width, dimensions.height, 1};
        image.mipLevels = image.arrayLayers = 1;
        image.samples = VK_SAMPLE_COUNT_1_BIT;
        image.usage = usage;
        if (linear) image.tiling = VK_IMAGE_TILING_LINEAR;
        if (vkCreateImage(device, &image, nullptr, &t.image)) return false;
        VkMemoryRequirements req;
        vkGetImageMemoryRequirements(device, t.image, &req);
        const auto flags = linear ? (VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT
                                    | VK_MEMORY_PROPERTY_HOST_CACHED_BIT) : VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT;
        if (!allocate(req, flags, t.memory)
            || vkBindImageMemory(device, t.image, t.memory, 0)) return false;
        VkImageViewCreateInfo vi {VK_STRUCTURE_TYPE_IMAGE_VIEW_CREATE_INFO};
        vi.image = t.image;
        vi.viewType = VK_IMAGE_VIEW_TYPE_2D;
        vi.format = type;
        vi.subresourceRange = colourRange;
        if (vkCreateImageView(device, &vi, nullptr, &t.view)) return false;
        if (!pass) return true;
        VkFramebufferCreateInfo fb {VK_STRUCTURE_TYPE_FRAMEBUFFER_CREATE_INFO};
        fb.renderPass = pass;
        fb.attachmentCount = 1;
        fb.pAttachments = &t.view;
        fb.width = dimensions.width;
        fb.height = dimensions.height;
        fb.layers = 1;
        return !vkCreateFramebuffer(device, &fb, nullptr, &t.framebuffer);
    }

    bool submit(VkCommandBuffer cmd) {
        VkSubmitInfo batch {VK_STRUCTURE_TYPE_SUBMIT_INFO};
        batch.commandBufferCount = 1;
        batch.pCommandBuffers = &cmd;
        if (vkResetFences(device,1,&done)) return false;
        {
            // Vulkan requires external synchronisation of a shared queue.
            // Each layer waits on its own fence outside the submit lock.
            std::lock_guard lock(driver->submit);
            if (vkQueueSubmit(driver->queue,1,&batch,done)) return false;
        }
        return !vkWaitForFences(device,1,&done,VK_TRUE,UINT64_MAX);
    }

    // Initialize a sampled texture before recording the reusable draw commands.
    // A null source clears the history read by the first frame.
    bool initialize(Texture& t, VkExtent2D dimensions, VkBuffer source = VK_NULL_HANDLE) {
        auto cmd = frames[0];
        VkCommandBufferBeginInfo begin {VK_STRUCTURE_TYPE_COMMAND_BUFFER_BEGIN_INFO};
        if (vkResetCommandPool(device, commands, 0) || vkBeginCommandBuffer(cmd, &begin)) return false;
        VkImageMemoryBarrier change {VK_STRUCTURE_TYPE_IMAGE_MEMORY_BARRIER};
        change.srcQueueFamilyIndex = change.dstQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED;
        change.image = t.image;
        change.subresourceRange = colourRange;
        change.newLayout = VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL;
        change.dstAccessMask = VK_ACCESS_TRANSFER_WRITE_BIT;
        vkCmdPipelineBarrier(cmd, VK_PIPELINE_STAGE_TOP_OF_PIPE_BIT, VK_PIPELINE_STAGE_TRANSFER_BIT,
                             0, 0, nullptr, 0, nullptr, 1, &change);
        if (source) {
            VkBufferImageCopy copy {};
            copy.imageSubresource = {VK_IMAGE_ASPECT_COLOR_BIT, 0, 0, 1};
            copy.imageExtent = {dimensions.width, dimensions.height, 1};
            vkCmdCopyBufferToImage(cmd, source, t.image, change.newLayout, 1, &copy);
        } else {
            VkClearColorValue black {};
            vkCmdClearColorImage(cmd, t.image, change.newLayout, &black, 1, &colourRange);
        }
        change.oldLayout = change.newLayout;
        change.newLayout = VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL;
        change.srcAccessMask = VK_ACCESS_TRANSFER_WRITE_BIT;
        change.dstAccessMask = VK_ACCESS_SHADER_READ_BIT;
        vkCmdPipelineBarrier(cmd, VK_PIPELINE_STAGE_TRANSFER_BIT, VK_PIPELINE_STAGE_ALL_COMMANDS_BIT,
                             0, 0, nullptr, 0, nullptr, 1, &change);
        return !vkEndCommandBuffer(cmd) && submit(cmd);
    }

    bool upload(Texture& asset, PixelData& image) {
        const VkExtent2D dimensions {image.width, image.height};
        const auto* bytes = image.rgba.data();
        if (!texture(asset, dimensions, rgba, VK_IMAGE_USAGE_SAMPLED_BIT | VK_IMAGE_USAGE_TRANSFER_DST_BIT))
            return false;
        Buffer staging;
        const auto length = size_t(dimensions.width) * dimensions.height * 4;
        bool ok = buffer(staging, length, VK_BUFFER_USAGE_TRANSFER_SRC_BIT);
        if (ok) {
            std::memcpy(staging.mapped, bytes, length);
            ok = initialize(asset, dimensions, staging.buffer);
        }
        release(staging);
        std::vector<uint8_t>().swap(image.rgba);
        return ok;
    }

    bool makeSurface(int i) {
        auto& s = surfaces[i];
        s = std::make_shared<Surface>();
        s->owner = driver;
        const auto usage = VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT | VK_IMAGE_USAGE_TRANSFER_SRC_BIT;
        if (!texture(s->target,size,format,usage,display.pass,direct)) return false;
        if (direct) {
            VkImageSubresource sub {VK_IMAGE_ASPECT_COLOR_BIT,0,0};
            VkSubresourceLayout layoutInfo {};
            vkGetImageSubresourceLayout(device,s->target.image,&sub,&layoutInfo);
            void* dataPtr = nullptr;
            if (vkMapMemory(device,s->target.memory,0,VK_WHOLE_SIZE,0,&dataPtr)) return false;
            s->bytes=static_cast<uint8_t*>(dataPtr)+layoutInfo.offset;
            s->stride=int(layoutInfo.rowPitch);
            s->target.mapped=true;
        } else {
            if (!buffer(s->pixels,size_t(size.width)*size.height*4,VK_BUFFER_USAGE_TRANSFER_DST_BIT)) return false;
            s->stride=int(size.width)*4;
            s->bytes=static_cast<uint8_t*>(s->pixels.mapped);
        }
        return true;
    }

    bool resize(unsigned width, unsigned height) {
        resetTarget();
        frame = 0;
        size = {width, height};
        // A linear colour attachment can be presented directly on UMA.
        // Otherwise the GPU copies to a cached host mapping. Neither path
        // needs to copy a completed frame on the message thread.
        VkImageFormatProperties props {};
        direct = !vkGetPhysicalDeviceImageFormatProperties(gpu,format,VK_IMAGE_TYPE_2D,
                    VK_IMAGE_TILING_LINEAR,VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT|VK_IMAGE_USAGE_TRANSFER_SRC_BIT,0,&props)
                && width<=props.maxExtent.width && height<=props.maxExtent.height;
#ifdef MUD_VULKAN_TEST
        direct = false; // The raw readback API requires tightly packed rows.
#endif
        if (direct && (!makeSurface(0) || !makeSurface(1))) direct=false;
        if (!direct && (!makeSurface(0) || !makeSurface(1))) return false;
        if (passes > 1) {
            layers.resize(plan.surfaces());
            for (auto& layer : layers)
                if (!texture(layer, size, half, VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT | VK_IMAGE_USAGE_SAMPLED_BIT
                             | VK_IMAGE_USAGE_TRANSFER_DST_BIT, intermediate.pass)) return false;
            if (!initialize(layers[1], size)) return false;
        }
        return !vkResetCommandPool(device, commands, 0) && record(0) && record(1);
    }

    void bindStage(const Stage& stage, uint32_t parity, uint32_t source) {
        const auto set = stage.sets[parity];
        auto write = [&](uint32_t slot, VkDescriptorType type, const VkDescriptorBufferInfo* block,
                         const VkDescriptorImageInfo* image) {
            VkWriteDescriptorSet w {VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET};
            w.dstSet = set;
            w.dstBinding = slot;
            w.descriptorCount = 1;
            w.descriptorType = type;
            w.pBufferInfo = block;
            w.pImageInfo = image;
            vkUpdateDescriptorSets(device, 1, &w, 0, nullptr);
        };
        auto sampled = [&](uint32_t slot, const Texture& t) {
            VkDescriptorImageInfo image {VK_NULL_HANDLE, t.view, VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL};
            write(slot, VK_DESCRIPTOR_TYPE_SAMPLED_IMAGE, nullptr, &image);
        };
        VkDescriptorBufferInfo block {data.buffer, 0, sizeof(Uniforms)};
        write(0, VK_DESCRIPTOR_TYPE_STORAGE_BUFFER, &block, nullptr);
        if (passes > 1) {
            VkDescriptorBufferInfo info {metadata.buffer, 0, sizeof(PassInfo)};
            write(1, VK_DESCRIPTOR_TYPE_UNIFORM_BUFFER_DYNAMIC, &info, nullptr);
            sampled(2, layers[1 - parity]);
            sampled(3, layers[source]);
        }
        if (sampler) {
            VkDescriptorImageInfo filter {sampler, VK_NULL_HANDLE, VK_IMAGE_LAYOUT_UNDEFINED};
            write(4, VK_DESCRIPTOR_TYPE_SAMPLER, nullptr, &filter);
        }
        if (asset.view) sampled(5, asset);
        for (size_t i = 0; i < plan.resources.size(); ++i) {
            const auto& r = plan.resources[i];
            if (r.kind == Resource::Texture) sampled(r.binding, textures[i]);
            else if (r.kind == Resource::Sampler) {
                VkDescriptorImageInfo filter {sampler, VK_NULL_HANDLE, VK_IMAGE_LAYOUT_UNDEFINED};
                write(r.binding, VK_DESCRIPTOR_TYPE_SAMPLER, nullptr, &filter);
            } else {
                VkDescriptorBufferInfo buf {buffers[i].buffer, 0, r.bytes};
                write(r.binding, descriptor(r.kind), &buf, nullptr);
            }
        }
    }

    // Descriptor sets are indexed by the source texture and history parity.
    // Per-pass offsets select a small aligned record from a single buffer.
    bool record(uint32_t parity) {
        auto cmd = frames[parity];
        const auto& target = surfaces[parity]->target;
        VkCommandBufferBeginInfo begin {VK_STRUCTURE_TYPE_COMMAND_BUFFER_BEGIN_INFO};
        if (vkBeginCommandBuffer(cmd, &begin)) return false;
        VkRenderPassBeginInfo draw {VK_STRUCTURE_TYPE_RENDER_PASS_BEGIN_INFO};
        VkClearValue clear {};
        draw.renderArea.extent = size;
        draw.clearValueCount = 1;
        draw.pClearValues = &clear;
        VkViewport viewport {0, 0, float(size.width), float(size.height), 0, 1};
        vkCmdSetViewport(cmd, 0, 1, &viewport);
        vkCmdSetScissor(cmd, 0, 1, &draw.renderArea);
        uint32_t source = passes == 1 ? 0 : 1 - parity;
        for (uint32_t i = 0; i < stages.size(); ++i) bindStage(stages[i], parity, i);
        auto bind = [&](VkPipelineBindPoint point, uint32_t pass) {
            const uint32_t offset = stride * pass;
            vkCmdBindDescriptorSets(cmd, point, pipelineLayout, 0, 1, &stages[source].sets[parity],
                                    passes > 1 ? 1 : 0, &offset);
        };
        // Persistent storage can be written by the previous frame. Queue
        // completion alone does not specify a device memory dependency.
        if (storageStages) {
            VkMemoryBarrier previous {VK_STRUCTURE_TYPE_MEMORY_BARRIER};
            previous.srcAccessMask = VK_ACCESS_SHADER_WRITE_BIT;
            previous.dstAccessMask = VK_ACCESS_SHADER_READ_BIT | VK_ACCESS_SHADER_WRITE_BIT;
            vkCmdPipelineBarrier(cmd, storageStages, storageStages,
                0, 1, &previous, 0, nullptr, 0, nullptr);
        }
        for (size_t i = 0; i < kernels.size(); ++i) {
            const auto grid = plan.kernels[i].grid(size.width, size.height);
            for (int dim = 0; dim < 3; ++dim)
                if (grid[dim] > limits.maxComputeWorkGroupCount[dim]) return false;
            vkCmdBindPipeline(cmd, VK_PIPELINE_BIND_POINT_COMPUTE, kernels[i]);
            bind(VK_PIPELINE_BIND_POINT_COMPUTE, 0);
            vkCmdDispatch(cmd, grid[0], grid[1], grid[2]);
            VkMemoryBarrier barrier {VK_STRUCTURE_TYPE_MEMORY_BARRIER};
            barrier.srcAccessMask = VK_ACCESS_SHADER_WRITE_BIT;
            barrier.dstAccessMask = VK_ACCESS_SHADER_READ_BIT | VK_ACCESS_SHADER_WRITE_BIT;
            vkCmdPipelineBarrier(cmd, VK_PIPELINE_STAGE_COMPUTE_SHADER_BIT,
                VK_PIPELINE_STAGE_COMPUTE_SHADER_BIT | VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT,
                0, 1, &barrier, 0, nullptr, 0, nullptr);
        }
        for (uint32_t i = 0; i < passes; ++i) {
            bind(VK_PIPELINE_BIND_POINT_GRAPHICS, i);
            const bool final = i + 1 == passes;
            const auto& pipeline = final ? display : intermediate;
            draw.renderPass = pipeline.pass;
            if (!final) source = Plan::output(i, parity);
            if (i > 0) {
                // Finish sampling before reusing a scratch attachment. Order
                // writes to any user storage shared by successive passes too.
                VkMemoryBarrier barrier {VK_STRUCTURE_TYPE_MEMORY_BARRIER};
                barrier.srcAccessMask = VK_ACCESS_SHADER_READ_BIT | VK_ACCESS_SHADER_WRITE_BIT;
                barrier.dstAccessMask = VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT | VK_ACCESS_SHADER_READ_BIT
                                      | VK_ACCESS_SHADER_WRITE_BIT;
                vkCmdPipelineBarrier(cmd, VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT,
                    VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT | VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT,
                    0, 1, &barrier, 0, nullptr, 0, nullptr);
            }
            draw.framebuffer = final ? target.framebuffer : layers[source].framebuffer;
            vkCmdBeginRenderPass(cmd, &draw, VK_SUBPASS_CONTENTS_INLINE);
            vkCmdBindPipeline(cmd, VK_PIPELINE_BIND_POINT_GRAPHICS, pipeline.handle);
            vkCmdDraw(cmd, 3, 1, 0, 0);
            vkCmdEndRenderPass(cmd);
        }
        if (direct) {
            VkImageMemoryBarrier host {VK_STRUCTURE_TYPE_IMAGE_MEMORY_BARRIER};
            host.srcAccessMask = VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT;
            host.dstAccessMask = VK_ACCESS_HOST_READ_BIT;
            host.oldLayout = VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL;
            host.newLayout = VK_IMAGE_LAYOUT_GENERAL;
            host.srcQueueFamilyIndex = host.dstQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED;
            host.image = target.image;
            host.subresourceRange = colourRange;
            vkCmdPipelineBarrier(cmd, VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT, VK_PIPELINE_STAGE_HOST_BIT,
                                 0, 0, nullptr, 0, nullptr, 1, &host);
        } else {
            VkBufferImageCopy copy {};
            copy.imageSubresource = {VK_IMAGE_ASPECT_COLOR_BIT, 0, 0, 1};
            copy.imageExtent = {size.width, size.height, 1};
            vkCmdCopyImageToBuffer(cmd, target.image, VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,
                                   surfaces[parity]->pixels.buffer, 1, &copy);
            VkMemoryBarrier host {VK_STRUCTURE_TYPE_MEMORY_BARRIER};
            host.srcAccessMask = VK_ACCESS_TRANSFER_WRITE_BIT;
            host.dstAccessMask = VK_ACCESS_HOST_READ_BIT;
            vkCmdPipelineBarrier(cmd, VK_PIPELINE_STAGE_TRANSFER_BIT, VK_PIPELINE_STAGE_HOST_BIT,
                                 0, 1, &host, 0, nullptr, 0, nullptr);
        }
        return !vkEndCommandBuffer(cmd);
    }

    static bool createDriver(Driver& out, bool compute) {
        auto& instance = out.instance;
        // The WGSL backend emits SPIR-V 1.3 with StorageBuffer pointers.
        VkApplicationInfo app {VK_STRUCTURE_TYPE_APPLICATION_INFO};
        app.apiVersion = VK_API_VERSION_1_1;
        VkInstanceCreateInfo info {VK_STRUCTURE_TYPE_INSTANCE_CREATE_INFO};
        info.pApplicationInfo = &app;
        if (vkCreateInstance(&info, nullptr, &instance)) return false;
        uint32_t count = 0;
        if (vkEnumeratePhysicalDevices(instance, &count, nullptr) || !count) return false;
        std::vector<VkPhysicalDevice> devices(count);
        if (vkEnumeratePhysicalDevices(instance, &count, devices.data())) return false;
        for (auto candidate : devices) {
            VkPhysicalDeviceProperties properties;
            vkGetPhysicalDeviceProperties(candidate, &properties);
            if (properties.apiVersion < VK_API_VERSION_1_1) continue;
            vkGetPhysicalDeviceQueueFamilyProperties(candidate, &count, nullptr);
            std::vector<VkQueueFamilyProperties> props(count);
            vkGetPhysicalDeviceQueueFamilyProperties(candidate, &count, props.data());
            for (uint32_t i = 0; i < count; ++i) {
                if (!(props[i].queueFlags & VK_QUEUE_GRAPHICS_BIT)) continue;
                if (compute && !(props[i].queueFlags & VK_QUEUE_COMPUTE_BIT)) continue;
                float priority = 0.5f;
                VkDeviceQueueCreateInfo q {VK_STRUCTURE_TYPE_DEVICE_QUEUE_CREATE_INFO};
                q.queueFamilyIndex = i;
                q.queueCount = 1;
                q.pQueuePriorities = &priority;
                VkDeviceCreateInfo d {VK_STRUCTURE_TYPE_DEVICE_CREATE_INFO};
                VkPhysicalDeviceFeatures supported {}, features {};
                vkGetPhysicalDeviceFeatures(candidate, &supported);
                features.fragmentStoresAndAtomics = supported.fragmentStoresAndAtomics;
                features.robustBufferAccess = supported.robustBufferAccess;
                d.pEnabledFeatures = &features;
                d.queueCreateInfoCount = 1;
                d.pQueueCreateInfos = &q;
                if (vkCreateDevice(candidate, &d, nullptr, &out.device)) continue;
                out.family = i;
                out.gpu = candidate;
                out.limits = properties.limits;
                out.compute = (props[i].queueFlags & VK_QUEUE_COMPUTE_BIT) != 0;
                vkGetDeviceQueue(out.device, i, 0, &out.queue);
                VkPipelineCacheCreateInfo cache {VK_STRUCTURE_TYPE_PIPELINE_CACHE_CREATE_INFO};
                // A pipeline cache is optional, including on low-memory devices.
                VkPipelineCache handle {};
                if (!vkCreatePipelineCache(out.device,&cache,nullptr,&handle)) out.pipelines = handle;
                return true;
            }
        }
        return false;
    }

    bool makeDevice() {
        // Weak ownership lets the last pass (or displayed image) release
        // the driver before the host unloads this plugin.
        static std::weak_ptr<Driver> shared;
        static std::mutex creation;
        {
            std::lock_guard lock(creation);
            driver = shared.lock();
            if (!driver || (!plan.kernels.empty() && !driver->compute)) {
                driver = std::make_shared<Driver>();
                if (!createDriver(*driver,!plan.kernels.empty())) return false;
                shared = driver;
            }
        }
        device = driver->device;
        gpu = driver->gpu;
        limits = driver->limits;
        VkCommandPoolCreateInfo cp {VK_STRUCTURE_TYPE_COMMAND_POOL_CREATE_INFO};
        cp.queueFamilyIndex = driver->family;
        if (vkCreateCommandPool(device, &cp, nullptr, &commands)) return false;
        VkCommandBufferAllocateInfo a {VK_STRUCTURE_TYPE_COMMAND_BUFFER_ALLOCATE_INFO};
        a.commandPool = commands;
        a.commandBufferCount = 2;
        VkFenceCreateInfo f {VK_STRUCTURE_TYPE_FENCE_CREATE_INFO};
        return !vkCreateFence(device,&f,nullptr,&done) && !vkAllocateCommandBuffers(device, &a, frames);
    }

    static VkDescriptorType descriptor(Resource::Kind kind) {
        switch (kind) {
            case Resource::Texture: return VK_DESCRIPTOR_TYPE_SAMPLED_IMAGE;
            case Resource::Sampler: return VK_DESCRIPTOR_TYPE_SAMPLER;
            case Resource::Uniform: return VK_DESCRIPTOR_TYPE_UNIFORM_BUFFER;
            default: return VK_DESCRIPTOR_TYPE_STORAGE_BUFFER;
        }
    }

    bool bindData() {
        if (!buffer(data, sizeof(Uniforms), VK_BUFFER_USAGE_STORAGE_BUFFER_BIT)) return false;
        constexpr uint32_t copies = 2;
        stages.resize(std::max(1u, plan.surfaces()));
        const uint32_t sets = copies * uint32_t(stages.size());
        const VkShaderStageFlags all = VK_SHADER_STAGE_FRAGMENT_BIT |
            (plan.kernels.empty() ? 0u : uint32_t(VK_SHADER_STAGE_COMPUTE_BIT));
        std::vector<VkDescriptorSetLayoutBinding> bindings;
        std::vector<VkDescriptorPoolSize> capacity;
        auto add = [&](uint32_t slot, VkDescriptorType type, VkShaderStageFlags usage = 0) {
            bindings.push_back({slot, type, 1, usage ? usage : all, nullptr});
            for (auto& pool : capacity) {
                if (pool.type != type) continue;
                pool.descriptorCount += sets;
                return;
            }
            capacity.push_back({type, sets});
        };
        add(0, VK_DESCRIPTOR_TYPE_STORAGE_BUFFER);
        if (passes > 1) {
            stride = uint32_t(std::max<VkDeviceSize>(sizeof(PassInfo), limits.minUniformBufferOffsetAlignment));
            if (passes > UINT32_MAX / stride || !buffer(metadata, size_t(stride) * passes,
                                                        VK_BUFFER_USAGE_UNIFORM_BUFFER_BIT)) return false;
            add(1, VK_DESCRIPTOR_TYPE_UNIFORM_BUFFER_DYNAMIC);
            add(2, VK_DESCRIPTOR_TYPE_SAMPLED_IMAGE);
            add(3, VK_DESCRIPTOR_TYPE_SAMPLED_IMAGE);
        }
        if (plan.needsSampler()) {
            add(4, VK_DESCRIPTOR_TYPE_SAMPLER);
            VkSamplerCreateInfo filter {VK_STRUCTURE_TYPE_SAMPLER_CREATE_INFO};
            filter.magFilter = filter.minFilter = VK_FILTER_LINEAR;
            filter.addressModeU = filter.addressModeV = filter.addressModeW = VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_EDGE;
            if (vkCreateSampler(device, &filter, nullptr, &sampler)) return false;
        }
        if (asset.view) add(5, VK_DESCRIPTOR_TYPE_SAMPLED_IMAGE);
        textures.resize(plan.resources.size());
        buffers.resize(plan.resources.size());
        for (size_t i = 0; i < plan.resources.size(); ++i) {
            auto& r = plan.resources[i];
            auto usage = ((r.stages & 1) ? VK_SHADER_STAGE_FRAGMENT_BIT : 0)
                       | ((r.stages & 2) ? VK_SHADER_STAGE_COMPUTE_BIT : 0);
            add(r.binding, descriptor(r.kind), usage);
            if (r.kind == Resource::Texture) {
                if (!upload(textures[i], r.image)) return false;
            } else if (r.kind != Resource::Sampler) {
                const bool uniform = r.kind == Resource::Uniform;
                if (r.bytes > (uniform ? limits.maxUniformBufferRange : limits.maxStorageBufferRange)) return false;
                if (uniform) {
                    if (!buffer(buffers[i],r.bytes,VK_BUFFER_USAGE_UNIFORM_BUFFER_BIT)) return false;
                    std::memset(buffers[i].mapped,0,r.bytes);
                } else {
                    if (r.stages & 1) storageStages |= VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT;
                    if (r.stages & 2) storageStages |= VK_PIPELINE_STAGE_COMPUTE_SHADER_BIT;
                }
            }
        }
        if (!prepareStorage()) return false;
        VkDescriptorSetLayoutCreateInfo l {VK_STRUCTURE_TYPE_DESCRIPTOR_SET_LAYOUT_CREATE_INFO};
        l.bindingCount = uint32_t(bindings.size());
        l.pBindings = bindings.data();
        if (vkCreateDescriptorSetLayout(device, &l, nullptr, &layout)) return false;
        VkDescriptorPoolCreateInfo p {VK_STRUCTURE_TYPE_DESCRIPTOR_POOL_CREATE_INFO};
        p.maxSets = sets;
        p.poolSizeCount = uint32_t(capacity.size());
        p.pPoolSizes = capacity.data();
        if (vkCreateDescriptorPool(device, &p, nullptr, &descriptors)) return false;
        VkDescriptorSetLayout layouts[] {layout, layout};
        VkDescriptorSetAllocateInfo a {VK_STRUCTURE_TYPE_DESCRIPTOR_SET_ALLOCATE_INFO};
        a.descriptorPool = descriptors;
        a.descriptorSetCount = copies;
        a.pSetLayouts = layouts;
        for (auto& stage : stages) {
            if (vkAllocateDescriptorSets(device, &a, stage.sets)) return false;
        }
        VkPipelineLayoutCreateInfo pl {VK_STRUCTURE_TYPE_PIPELINE_LAYOUT_CREATE_INFO};
        pl.setLayoutCount = 1;
        pl.pSetLayouts = &layout;
        if (vkCreatePipelineLayout(device, &pl, nullptr, &pipelineLayout)) return false;
        for (const auto& step : plan.kernels) {
            const auto& t = step.threads;
            if (uint64_t(t[0]) * t[1] * t[2] > limits.maxComputeWorkGroupInvocations) return false;
            for (int j = 0; j < 3; ++j) if (t[j] > limits.maxComputeWorkGroupSize[j]) return false;
            VkComputePipelineCreateInfo ci {VK_STRUCTURE_TYPE_COMPUTE_PIPELINE_CREATE_INFO};
            ci.layout = pipelineLayout;
            ci.stage.sType = VK_STRUCTURE_TYPE_PIPELINE_SHADER_STAGE_CREATE_INFO;
            ci.stage.stage = VK_SHADER_STAGE_COMPUTE_BIT;
            ci.stage.module = module;
            ci.stage.pName = step.entry.c_str();
            VkPipeline kernel {};
            if (vkCreateComputePipelines(device, driver->pipelines, 1, &ci, nullptr, &kernel)) return false;
            kernels.push_back(kernel);
        }
        return true;
    }

    bool makePipeline(Pipeline& out, VkFormat type) {
        const bool sampled = type == half;
        VkAttachmentDescription attachment {};
        attachment.format = type;
        attachment.samples = VK_SAMPLE_COUNT_1_BIT;
        attachment.loadOp = plan.discard ? VK_ATTACHMENT_LOAD_OP_CLEAR : VK_ATTACHMENT_LOAD_OP_DONT_CARE;
        attachment.storeOp = VK_ATTACHMENT_STORE_OP_STORE;
        attachment.finalLayout = sampled ? VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL : VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL;
        VkAttachmentReference ref {0, VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL};
        VkSubpassDescription sub {};
        sub.pipelineBindPoint = VK_PIPELINE_BIND_POINT_GRAPHICS;
        sub.colorAttachmentCount = 1;
        sub.pColorAttachments = &ref;
        VkSubpassDependency dependency {0, VK_SUBPASS_EXTERNAL,
            VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT,
            sampled ? VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT : VK_PIPELINE_STAGE_TRANSFER_BIT,
            VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT,
            sampled ? VK_ACCESS_SHADER_READ_BIT : VK_ACCESS_TRANSFER_READ_BIT, 0};
        VkRenderPassCreateInfo r {VK_STRUCTURE_TYPE_RENDER_PASS_CREATE_INFO};
        r.attachmentCount = r.subpassCount = r.dependencyCount = 1;
        r.pAttachments = &attachment;
        r.pSubpasses = &sub;
        r.pDependencies = &dependency;
        if (vkCreateRenderPass(device, &r, nullptr, &out.pass)) return false;

        VkPipelineShaderStageCreateInfo stages[2] {};
        for (auto& stage : stages) {
            stage.sType = VK_STRUCTURE_TYPE_PIPELINE_SHADER_STAGE_CREATE_INFO;
            stage.module = module;
        }
        stages[0].stage = VK_SHADER_STAGE_VERTEX_BIT;
        stages[0].pName = "mudVertex";
        stages[1].stage = VK_SHADER_STAGE_FRAGMENT_BIT;
        stages[1].pName = "mudFragment";
        VkPipelineVertexInputStateCreateInfo vertex {VK_STRUCTURE_TYPE_PIPELINE_VERTEX_INPUT_STATE_CREATE_INFO};
        VkPipelineInputAssemblyStateCreateInfo assembly {VK_STRUCTURE_TYPE_PIPELINE_INPUT_ASSEMBLY_STATE_CREATE_INFO};
        assembly.topology = VK_PRIMITIVE_TOPOLOGY_TRIANGLE_LIST;
        VkPipelineRasterizationStateCreateInfo raster {VK_STRUCTURE_TYPE_PIPELINE_RASTERIZATION_STATE_CREATE_INFO};
        raster.lineWidth = 1;
        VkPipelineMultisampleStateCreateInfo samples {VK_STRUCTURE_TYPE_PIPELINE_MULTISAMPLE_STATE_CREATE_INFO};
        samples.rasterizationSamples = VK_SAMPLE_COUNT_1_BIT;
        VkPipelineColorBlendAttachmentState colour {};
        colour.colorWriteMask = VK_COLOR_COMPONENT_R_BIT | VK_COLOR_COMPONENT_G_BIT
                              | VK_COLOR_COMPONENT_B_BIT | VK_COLOR_COMPONENT_A_BIT;
        VkPipelineColorBlendStateCreateInfo blend {VK_STRUCTURE_TYPE_PIPELINE_COLOR_BLEND_STATE_CREATE_INFO};
        blend.attachmentCount = 1;
        blend.pAttachments = &colour;
        VkPipelineViewportStateCreateInfo viewport {VK_STRUCTURE_TYPE_PIPELINE_VIEWPORT_STATE_CREATE_INFO};
        viewport.viewportCount = viewport.scissorCount = 1;
        const VkDynamicState dynamic[] { VK_DYNAMIC_STATE_VIEWPORT, VK_DYNAMIC_STATE_SCISSOR };
        VkPipelineDynamicStateCreateInfo dyn {VK_STRUCTURE_TYPE_PIPELINE_DYNAMIC_STATE_CREATE_INFO};
        dyn.dynamicStateCount = 2;
        dyn.pDynamicStates = dynamic;
        VkGraphicsPipelineCreateInfo p {VK_STRUCTURE_TYPE_GRAPHICS_PIPELINE_CREATE_INFO};
        p.stageCount = 2;
        p.pStages = stages;
        p.pVertexInputState = &vertex;
        p.pInputAssemblyState = &assembly;
        p.pRasterizationState = &raster;
        p.pMultisampleState = &samples;
        p.pColorBlendState = &blend;
        p.pViewportState = &viewport;
        p.pDynamicState = &dyn;
        p.layout = pipelineLayout;
        p.renderPass = out.pass;
        return !vkCreateGraphicsPipelines(device, driver->pipelines, 1, &p, nullptr, &out.handle);
    }

public:
    VulkanPass() = default;
    VulkanPass(const VulkanPass&) = delete;
    VulkanPass& operator=(const VulkanPass&) = delete;
    ~VulkanPass() {
        if (device) {
            vkDestroyCommandPool(device, commands, nullptr);
            resetTarget();
            release(asset);
            vkDestroySampler(device, sampler, nullptr);
            release(metadata);
            for (auto& b : buffers) release(b);
            for (auto& t : textures) release(t);
            for (auto k : kernels) vkDestroyPipeline(device, k, nullptr);
            for (auto* p : {&display, &intermediate}) {
                vkDestroyPipeline(device, p->handle, nullptr);
                vkDestroyRenderPass(device, p->pass, nullptr);
            }
            vkDestroyShaderModule(device, module, nullptr);
            vkDestroyPipelineLayout(device, pipelineLayout, nullptr);
            vkDestroyDescriptorPool(device, descriptors, nullptr);
            vkDestroyDescriptorSetLayout(device, layout, nullptr);
            release(data);
            vkDestroyFence(device,done,nullptr);
        }

    }

    // No frame is in flight after render returns. Release mutable resources
    // on close, retaining immutable textures, modules, and pipelines only.
    void closeEditor() {
        resetTarget();
        frame = 0;
        lastTime = 0;
        for (size_t i=0;i<buffers.size();++i)
            if (plan.resources[i].kind == Resource::Buffer) release(buffers[i]);
    }

    bool prepareStorage() {
        for (size_t i=0;i<buffers.size();++i) {
            const auto& r = plan.resources[i];
            if (r.kind == Resource::Buffer && !buffer(buffers[i], r.bytes,
                    VK_BUFFER_USAGE_STORAGE_BUFFER_BIT | VK_BUFFER_USAGE_TRANSFER_DST_BIT)) return false;
        }
        if (storageStages) {
            auto cmd=frames[0];
            VkCommandBufferBeginInfo begin {VK_STRUCTURE_TYPE_COMMAND_BUFFER_BEGIN_INFO};
            if (vkResetCommandPool(device,commands,0) || vkBeginCommandBuffer(cmd,&begin)) return false;
            for (size_t i=0;i<buffers.size();++i)
                if (plan.resources[i].kind==Resource::Buffer)
                    vkCmdFillBuffer(cmd,buffers[i].buffer,0,VK_WHOLE_SIZE,0);
            VkMemoryBarrier init {VK_STRUCTURE_TYPE_MEMORY_BARRIER};
            init.srcAccessMask=VK_ACCESS_TRANSFER_WRITE_BIT;
            init.dstAccessMask=VK_ACCESS_SHADER_READ_BIT|VK_ACCESS_SHADER_WRITE_BIT;
            vkCmdPipelineBarrier(cmd,VK_PIPELINE_STAGE_TRANSFER_BIT,storageStages,0,1,&init,0,nullptr,0,nullptr);
            if (vkEndCommandBuffer(cmd) || !submit(cmd)) return false;
        }
        return true;
    }

    bool init(const std::string& hex, Plan config = {}) {
        plan = std::move(config);
        passes = plan.passes;
        if (!passes) return false;
        if (hex.size() < 40 || hex.size() % 8) return false;
        std::vector<uint32_t> code(hex.size() / 8);
        const char* ptr = hex.data();
        for (auto& word : code) {
            auto result = std::from_chars(ptr, ptr + 8, word, 16);
            if (result.ec != std::errc() || result.ptr != ptr + 8) return false;
            ptr += 8;
        }
        if (code[0] != 0x07230203 || !makeDevice()) return false;
        VkShaderModuleCreateInfo info {VK_STRUCTURE_TYPE_SHADER_MODULE_CREATE_INFO};
        info.codeSize = code.size() * sizeof(uint32_t);
        info.pCode = code.data();
        return !vkCreateShaderModule(device, &info, nullptr, &module)
            && (!plan.asset.width || upload(asset, plan.asset))
            && bindData() && makePipeline(display, format)
            && (passes == 1 || makePipeline(intermediate, half));
    }

    const uint8_t* render(const Uniforms& uniforms) { return render(uniforms, uniforms.time); }

    const uint8_t* render(const Uniforms& uniforms, double time, const std::vector<float>& params = {}) {
        unsigned w = unsigned(uniforms.width), h = unsigned(uniforms.height);
        if (!w || !h || w > maxAxis || h > maxAxis || w * h > maxPixels) return nullptr;
        if ((size.width != w || size.height != h) && !resize(w, h)) return nullptr;
        if (plan.spectra == All || !frame) std::memcpy(data.mapped, &uniforms, sizeof(uniforms));
        else {
            std::memcpy(data.mapped, &uniforms, offsetof(Uniforms,input));
            auto* dst = static_cast<uint8_t*>(data.mapped);
            if (plan.spectra & Input) std::memcpy(dst+offsetof(Uniforms,input),uniforms.input.data(),sizeof(uniforms.input));
            if (plan.spectra & Output) std::memcpy(dst+offsetof(Uniforms,output),uniforms.output.data(),sizeof(uniforms.output));
            if (plan.spectra & Delta) std::memcpy(dst+offsetof(Uniforms,delta),uniforms.delta.data(),sizeof(uniforms.delta));
            std::memcpy(static_cast<uint8_t*>(data.mapped)+offsetof(Uniforms,custom),
                        uniforms.custom.data(), sizeof(uniforms.custom));
        }
        for (size_t i = 0; i < plan.resources.size(); ++i)
            if (plan.resources[i].kind == Resource::Uniform)
                plan.resources[i].update(buffers[i].mapped, params);
        if (passes > 1) {
            const float dt = frame ? float(std::clamp(time - lastTime, 0., 0.1)) : 0.f;
            for (uint32_t i = 0; i < passes; ++i) {
                const PassInfo info {i, passes, frame, dt};
                std::memcpy(static_cast<uint8_t*>(metadata.mapped) + stride * i, &info, sizeof(info));
            }
        }
        if (surfaces[frame & 1].use_count()!=1 || !submit(frames[frame & 1])) return nullptr;
        lastTime = time;
        ++frame;
        return surfaces[(frame-1)&1]->bytes;
    }
    auto completedSurface() const {
        return surfaces[(frame-1)&1];
    }
};

} // namespace mud::host::shader

#ifndef MUD_VULKAN_TEST
#include "NativeAnalysis.hpp"
#include "ShaderImage.hpp"
#include <juce_graphics/juce_graphics.h>
#include <condition_variable>
#include <thread>

namespace mud::host {

struct ShaderProgram {
    shader::VulkanPass pass;
    bool compiled = false;
};

class NativeShader final {
public:
    NativeShader(const juce::String& hex, const juce::var& n, std::shared_ptr<ShaderProgram> program)
        : cached(std::move(program)), scale(n.getProperty("scale", 1.)), period(1000. / double(n.getProperty("fps", 30))),
          spectra(shader::spectrumDemand(n["gpu"])) {
        worker = std::thread([this, code = cached->compiled ? std::string{} : hex.toStdString(), n] { run(code, n); });
    }
    ~NativeShader() {
        if (!worker.joinable()) return;
        {
            std::lock_guard lock(mutex);
            quit = true;
        }
        changed.notify_one();
        worker.join();
    }
    template <class Controls>
    bool tick(double width, double height, const Controls& controls, const AnalysisFrame& frame,
              double rehearsalTime = -1.0, const std::array<float, 64>& custom = {}) {
        if (!(width > 0 && height > 0)) return false;
        const bool offline = rehearsalTime >= 0;
        std::unique_lock lock(mutex);
        if (offline) changed.wait(lock, [&] { return !pending || failed; });
        if (failed || pending) return false;
        const double now = juce::Time::getMillisecondCounterHiRes();
        bool repaint = false;
        if (completed.isValid()) {
            publish();
            repaint = true;
        }
        // Keep fractional deadlines across integral millisecond timer ticks.
        if (offline || now + 1.0 >= nextFrame) {
            if (nextFrame == 0) start = now;
            nextFrame = (now - nextFrame >= period ? now : nextFrame) + period;
            const auto [w, h] = shader::extent(width * scale, height * scale);
            requestTime = offline ? rehearsalTime : (now - start) * 0.001;
            shader::pack(request, w, h, requestTime, controls, frame, custom, spectra);
            shader::capture(params, controls);
            pending = true;
            changed.notify_one();
            if (offline) {
                changed.wait(lock, [&] { return !pending || failed; });
                if (failed) return false;
                publish();
                repaint = true;
            }
        }
        return repaint;
    }

    void draw(juce::Graphics& g, juce::Rectangle<float> bounds) const {
        if (bitmap.isNull()) return;
        g.setOpacity(1.f);
        g.drawImage(bitmap, bounds);
    }

private:
    void publish() {
        // JUCE move assignment swaps references. Drop the former front
        // image here so the next submission can reuse its mapped storage.
        bitmap = completed;
        completed = {};
    }

    void run(const std::string& code, const juce::var& node) {
        auto& pass = cached->pass;
        shader::Plan plan;
        const bool ready = cached->compiled ? pass.prepareStorage()
            : shader::readPlan(plan, node) && pass.init(code, std::move(plan));
        cached->compiled = ready;
        std::unique_lock lock(mutex);
        failed = !ready;
        while (!failed) {
            changed.wait(lock, [&] { return pending || quit; });
            if (quit) break;
            // The UI leaves request and completed untouched while pending.
            lock.unlock();
            const auto* result = pass.render(request, requestTime, params);
            if (result) {
                auto surface = pass.completedSurface();
                completed = juce::Image(*new shader::ShaderImage(surface,surface->bytes,surface->stride,
                                                             int(request.width),int(request.height)));
            }
            lock.lock();
            failed = !result;
            pending = false;
            changed.notify_one();
        }
        changed.notify_one();
        lock.unlock();
        if (ready) pass.closeEditor();
        if (failed) cached->compiled = false;
    }

    const std::shared_ptr<ShaderProgram> cached;
    const double scale, period;
    const unsigned spectra;
    std::thread worker;
    std::mutex mutex;
    std::condition_variable changed;
    shader::Uniforms request {};
    std::vector<float> params;
    juce::Image completed;
    bool pending = false, failed = false, quit = false;
    double nextFrame = 0, start = 0, requestTime = 0;
    juce::Image bitmap;
};

} // namespace mud::host
#endif
