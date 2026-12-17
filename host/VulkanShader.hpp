#pragma once
#include "ShaderData.hpp"
#include <vulkan/vulkan.h>
#include <charconv>
#include <cstring>
#include <string>
#include <vector>

// Vulkan 1.1, no window surface or swapchain. All driver calls, including
// startup and readback, happen on the layer's worker. One request at a time
// keeps the work bounded when a GPU is slower than the editor refresh.
namespace mud::host::shader {

class VulkanPass final {
    VkInstance instance {};
    VkPhysicalDevice gpu {};
    VkDevice device {};
    VkQueue queue {};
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
    };
    struct Stage {
        Buffer info;
        VkDescriptorSet sets[2] {};
    };
    Buffer data, pixels;
    Texture target, asset;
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
        return allocate(req, VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT, b.memory)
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
        release(target);
        for (auto& layer : layers) release(layer);
        release(pixels);
        size = {};
    }

    bool texture(Texture& t, VkExtent2D dimensions, VkFormat type, VkImageUsageFlags usage,
                 VkRenderPass pass = VK_NULL_HANDLE) {
        VkImageCreateInfo image {VK_STRUCTURE_TYPE_IMAGE_CREATE_INFO};
        image.imageType = VK_IMAGE_TYPE_2D;
        image.format = type;
        image.extent = {dimensions.width, dimensions.height, 1};
        image.mipLevels = image.arrayLayers = 1;
        image.samples = VK_SAMPLE_COUNT_1_BIT;
        image.usage = usage;
        if (vkCreateImage(device, &image, nullptr, &t.image)) return false;
        VkMemoryRequirements req;
        vkGetImageMemoryRequirements(device, t.image, &req);
        if (!allocate(req, VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT, t.memory)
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
        return !vkQueueSubmit(queue, 1, &batch, VK_NULL_HANDLE) && !vkQueueWaitIdle(queue);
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
        vkCmdPipelineBarrier(cmd, VK_PIPELINE_STAGE_TRANSFER_BIT, VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT,
                             0, 0, nullptr, 0, nullptr, 1, &change);
        return !vkEndCommandBuffer(cmd) && submit(cmd);
    }

    bool upload(VkExtent2D dimensions, const uint8_t* bytes) {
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
        return ok;
    }

    bool resize(unsigned width, unsigned height) {
        resetTarget();
        frame = 0;
        size = {width, height};
        if (!texture(target, size, format, VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT | VK_IMAGE_USAGE_TRANSFER_SRC_BIT,
                     display.pass) || !buffer(pixels, width * height * 4, VK_BUFFER_USAGE_TRANSFER_DST_BIT))
            return false;
        if (passes > 1) {
            layers.resize(passes);
            for (auto& layer : layers)
                if (!texture(layer, size, half, VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT | VK_IMAGE_USAGE_SAMPLED_BIT
                             | VK_IMAGE_USAGE_TRANSFER_DST_BIT, intermediate.pass)) return false;
            if (!initialize(layers[1], size)) return false;
        }
        return !vkResetCommandPool(device, commands, 0) && record(0) && (passes == 1 || record(1));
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
            VkDescriptorBufferInfo info {stage.info.buffer, 0, sizeof(PassInfo)};
            write(1, VK_DESCRIPTOR_TYPE_UNIFORM_BUFFER, &info, nullptr);
            sampled(2, layers[1 - parity]);
            sampled(3, layers[source]);
        }
        if (sampler) {
            VkDescriptorImageInfo filter {sampler, VK_NULL_HANDLE, VK_IMAGE_LAYOUT_UNDEFINED};
            write(4, VK_DESCRIPTOR_TYPE_SAMPLER, nullptr, &filter);
        }
        if (asset.view) sampled(5, asset);
    }

    // Record both sides of the history swap once per size. Each pass has its
    // own descriptor set, so no descriptors change while commands are live.
    bool record(uint32_t parity) {
        auto cmd = frames[parity];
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
        uint32_t source = 1 - parity;
        for (uint32_t i = 0; i < passes; ++i) {
            const auto& stage = stages[i];
            bindStage(stage, parity, source);
            const bool final = i + 1 == passes;
            const auto& pipeline = final ? display : intermediate;
            draw.renderPass = pipeline.pass;
            if (!final) source = i == 0 ? parity : i + 1;
            draw.framebuffer = final ? target.framebuffer : layers[source].framebuffer;
            vkCmdBeginRenderPass(cmd, &draw, VK_SUBPASS_CONTENTS_INLINE);
            vkCmdBindPipeline(cmd, VK_PIPELINE_BIND_POINT_GRAPHICS, pipeline.handle);
            vkCmdBindDescriptorSets(cmd, VK_PIPELINE_BIND_POINT_GRAPHICS, pipelineLayout, 0, 1,
                                    &stage.sets[parity], 0, nullptr);
            vkCmdDraw(cmd, 3, 1, 0, 0);
            vkCmdEndRenderPass(cmd);
        }
        VkBufferImageCopy copy {};
        copy.imageSubresource = {VK_IMAGE_ASPECT_COLOR_BIT, 0, 0, 1};
        copy.imageExtent = {size.width, size.height, 1};
        vkCmdCopyImageToBuffer(cmd, target.image, VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL, pixels.buffer, 1, &copy);
        VkMemoryBarrier host {VK_STRUCTURE_TYPE_MEMORY_BARRIER};
        host.srcAccessMask = VK_ACCESS_TRANSFER_WRITE_BIT;
        host.dstAccessMask = VK_ACCESS_HOST_READ_BIT;
        vkCmdPipelineBarrier(cmd, VK_PIPELINE_STAGE_TRANSFER_BIT, VK_PIPELINE_STAGE_HOST_BIT,
                             0, 1, &host, 0, nullptr, 0, nullptr);
        return !vkEndCommandBuffer(cmd);
    }

    bool makeDevice() {
        // Naga emits SPV_KHR_storage_buffer_storage_class, core in 1.1.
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
                float priority = 0.5f;
                VkDeviceQueueCreateInfo q {VK_STRUCTURE_TYPE_DEVICE_QUEUE_CREATE_INFO};
                q.queueFamilyIndex = i;
                q.queueCount = 1;
                q.pQueuePriorities = &priority;
                VkDeviceCreateInfo d {VK_STRUCTURE_TYPE_DEVICE_CREATE_INFO};
                d.queueCreateInfoCount = 1;
                d.pQueueCreateInfos = &q;
                if (vkCreateDevice(candidate, &d, nullptr, &device)) continue;
                gpu = candidate;
                vkGetDeviceQueue(device, i, 0, &queue);
                VkCommandPoolCreateInfo cp {VK_STRUCTURE_TYPE_COMMAND_POOL_CREATE_INFO};
                cp.queueFamilyIndex = i;
                if (vkCreateCommandPool(device, &cp, nullptr, &commands)) return false;
                VkCommandBufferAllocateInfo a {VK_STRUCTURE_TYPE_COMMAND_BUFFER_ALLOCATE_INFO};
                a.commandPool = commands;
                a.commandBufferCount = passes > 1 ? 2 : 1;
                return !vkAllocateCommandBuffers(device, &a, frames);
            }
        }
        return false;
    }

    bool bindData() {
        if (!buffer(data, sizeof(Uniforms), VK_BUFFER_USAGE_STORAGE_BUFFER_BIT)) return false;
        const uint32_t copies = passes > 1 ? 2 : 1;
        const uint32_t sets = copies * passes;
        std::vector<VkDescriptorSetLayoutBinding> bindings;
        std::vector<VkDescriptorPoolSize> capacity;
        auto add = [&](uint32_t slot, VkDescriptorType type) {
            bindings.push_back({slot, type, 1, VK_SHADER_STAGE_FRAGMENT_BIT, nullptr});
            for (auto& pool : capacity) {
                if (pool.type != type) continue;
                pool.descriptorCount += sets;
                return;
            }
            capacity.push_back({type, sets});
        };
        add(0, VK_DESCRIPTOR_TYPE_STORAGE_BUFFER);
        if (passes > 1) {
            add(1, VK_DESCRIPTOR_TYPE_UNIFORM_BUFFER);
            add(2, VK_DESCRIPTOR_TYPE_SAMPLED_IMAGE);
            add(3, VK_DESCRIPTOR_TYPE_SAMPLED_IMAGE);
        }
        if (passes > 1 || asset.view) {
            add(4, VK_DESCRIPTOR_TYPE_SAMPLER);
            VkSamplerCreateInfo filter {VK_STRUCTURE_TYPE_SAMPLER_CREATE_INFO};
            filter.magFilter = filter.minFilter = VK_FILTER_LINEAR;
            filter.addressModeU = filter.addressModeV = filter.addressModeW = VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_EDGE;
            if (vkCreateSampler(device, &filter, nullptr, &sampler)) return false;
        }
        if (asset.view) add(5, VK_DESCRIPTOR_TYPE_SAMPLED_IMAGE);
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
        stages.resize(passes);
        for (auto& stage : stages) {
            if (passes > 1 && !buffer(stage.info, sizeof(PassInfo), VK_BUFFER_USAGE_UNIFORM_BUFFER_BIT))
                return false;
            if (vkAllocateDescriptorSets(device, &a, stage.sets)) return false;
        }
        VkPipelineLayoutCreateInfo pl {VK_STRUCTURE_TYPE_PIPELINE_LAYOUT_CREATE_INFO};
        pl.setLayoutCount = 1;
        pl.pSetLayouts = &layout;
        return !vkCreatePipelineLayout(device, &pl, nullptr, &pipelineLayout);
    }

    bool makePipeline(Pipeline& out, VkFormat type) {
        const bool sampled = type == half;
        VkAttachmentDescription attachment {};
        attachment.format = type;
        attachment.samples = VK_SAMPLE_COUNT_1_BIT;
        attachment.loadOp = VK_ATTACHMENT_LOAD_OP_CLEAR;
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
        return !vkCreateGraphicsPipelines(device, VK_NULL_HANDLE, 1, &p, nullptr, &out.handle);
    }

public:
    VulkanPass() = default;
    VulkanPass(const VulkanPass&) = delete;
    VulkanPass& operator=(const VulkanPass&) = delete;
    ~VulkanPass() {
        if (device) {
            vkDeviceWaitIdle(device);
            vkDestroyCommandPool(device, commands, nullptr);
            resetTarget();
            release(asset);
            vkDestroySampler(device, sampler, nullptr);
            for (auto& stage : stages) release(stage.info);
            for (auto* p : {&display, &intermediate}) {
                vkDestroyPipeline(device, p->handle, nullptr);
                vkDestroyRenderPass(device, p->pass, nullptr);
            }
            vkDestroyShaderModule(device, module, nullptr);
            vkDestroyPipelineLayout(device, pipelineLayout, nullptr);
            vkDestroyDescriptorPool(device, descriptors, nullptr);
            vkDestroyDescriptorSetLayout(device, layout, nullptr);
            release(data);
            vkDestroyDevice(device, nullptr);
        }
        if (instance) vkDestroyInstance(instance, nullptr);
    }

    bool init(const std::string& hex, uint32_t count = 1, VkExtent2D dimensions = {},
              const std::vector<uint8_t>& image = {}) {
        if (count < 1 || count > 4) return false;
        passes = count;
        if (!image.empty() && (!dimensions.width || !dimensions.height
            || size_t(dimensions.width) * dimensions.height * 4 != image.size())) return false;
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
            && (image.empty() || upload(dimensions, image.data()))
            && bindData() && makePipeline(display, format)
            && (passes == 1 || makePipeline(intermediate, half));
    }

    const uint8_t* render(const Uniforms& uniforms) { return render(uniforms, uniforms.time); }

    const uint8_t* render(const Uniforms& uniforms, double time) {
        unsigned w = unsigned(uniforms.width), h = unsigned(uniforms.height);
        if (!w || !h || w > maxAxis || h > maxAxis || w * h > maxPixels) return nullptr;
        if ((size.width != w || size.height != h) && !resize(w, h)) return nullptr;
        std::memcpy(data.mapped, &uniforms, sizeof(uniforms));
        if (passes > 1) {
            const float dt = frame ? float(std::clamp(time - lastTime, 0., 0.1)) : 0.f;
            for (uint32_t i = 0; i < passes; ++i) {
                const PassInfo info {i, passes, frame, dt};
                std::memcpy(stages[i].info.mapped, &info, sizeof(info));
            }
        }
        if (!submit(frames[passes == 1 ? 0 : frame & 1])) return nullptr;
        lastTime = time;
        ++frame;
        return static_cast<const uint8_t*>(pixels.mapped);
    }
};

} // namespace mud::host::shader

#ifndef MUD_VULKAN_TEST
#include "NativeAnalysis.hpp"
#include <juce_graphics/juce_graphics.h>
#include <condition_variable>
#include <mutex>
#include <thread>

namespace mud::host {

class NativeShader final {
public:
    explicit NativeShader(const juce::String& hex, const juce::var& n = {})
        : scale(n.getProperty("scale", 1.)), period(1000. / double(n.getProperty("fps", 30))) {
        if (hex.isEmpty()) { failed = true; return; }
        worker = std::thread([this, code = hex.toStdString(), passes = int(n.getProperty("passes", 1)),
                              image = n["image"].toString()] { run(code, passes, image); });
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
        if (!completed.empty() && !offline) {
            publish();
            repaint = true;
        }
        // Keep fractional deadlines across integral millisecond timer ticks.
        if (offline || now + 1.0 >= nextFrame) {
            if (nextFrame == 0) start = now;
            nextFrame = (now - nextFrame >= period ? now : nextFrame) + period;
            const auto [w, h] = shader::extent(width * scale, height * scale);
            requestTime = offline ? rehearsalTime : (now - start) * 0.001;
            shader::pack(request, w, h, requestTime, controls, frame, custom);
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
        static_assert(JUCE_LITTLE_ENDIAN && sizeof(juce::PixelARGB) == 4);
        const auto w = int(request.width), h = int(request.height);
        if (bitmap.getWidth() != w || bitmap.getHeight() != h)
            bitmap = juce::Image(juce::Image::ARGB, w, h, false, juce::SoftwareImageType());
        juce::Image::BitmapData dest(bitmap, juce::Image::BitmapData::writeOnly);
        for (int y = 0; y < h; ++y)
            std::memcpy(dest.getLinePointer(y), completed.data() + y * w * 4, w * 4);
        completed.clear();
    }

    static bool prepare(shader::VulkanPass& pass, const std::string& code, int passes, const juce::String& image) {
        if (image.isEmpty()) return pass.init(code, passes);
        constexpr auto prefix = "data:image/png;base64,";
        juce::MemoryOutputStream bytes;
        if (!image.startsWith(prefix)
            || !juce::Base64::convertFromBase64(bytes, image.fromFirstOccurrenceOf(",", false, false)))
            return false;
        juce::MemoryInputStream stream(bytes.getData(), bytes.getDataSize(), false);
        auto decoded = juce::PNGImageFormat().decodeImage(stream);
        if (decoded.isNull()) return false;
        juce::Image::BitmapData pixels(decoded, juce::Image::BitmapData::readOnly);
        std::vector<uint8_t> rgba(size_t(pixels.width) * pixels.height * 4);
        auto* dest = rgba.data();
        for (int y = 0; y < pixels.height; ++y) for (int x = 0; x < pixels.width; ++x) {
            // JUCE stores premultiplied pixels. getPixelColour returns straight RGBA.
            auto c = pixels.getPixelColour(x, y);
            *dest++ = c.getRed();
            *dest++ = c.getGreen();
            *dest++ = c.getBlue();
            *dest++ = c.getAlpha();
        }
        return pass.init(code, passes, {uint32_t(pixels.width), uint32_t(pixels.height)}, rgba);
    }

    void run(const std::string& code, int passes, const juce::String& image) {
        shader::VulkanPass pass;
        const bool ready = prepare(pass, code, passes, image);
        std::unique_lock lock(mutex);
        failed = !ready;
        while (!failed) {
            changed.wait(lock, [&] { return pending || quit; });
            if (quit) break;
            // The UI leaves request and completed untouched while pending.
            lock.unlock();
            const auto* result = pass.render(request, requestTime);
            if (result) completed.assign(result, result + size_t(request.width * request.height) * 4);
            lock.lock();
            failed = !result;
            pending = false;
            changed.notify_one();
        }
        changed.notify_one();
    }

    const double scale, period;
    std::thread worker;
    std::mutex mutex;
    std::condition_variable changed;
    shader::Uniforms request {};
    std::vector<uint8_t> completed;
    bool pending = false, failed = false, quit = false;
    double nextFrame = 0, start = 0, requestTime = 0;
    juce::Image bitmap;
};

} // namespace mud::host
#endif
