#pragma once
#include <juce_graphics/juce_graphics.h>
#include <cstring>
#include <memory>

namespace mud::host::shader {
// Wrap the completed, premultiplied BGRA surface. Keep the mapping alive
// through every JUCE image reference, including resize and editor teardown.
class ShaderImage final : public juce::ImagePixelData {
    std::shared_ptr<void> owner;
    juce::uint8* bytes;
    int stride;
public:
    ShaderImage(std::shared_ptr<void> storage, void* data, int rowBytes, int w, int h)
        : ImagePixelData(juce::Image::ARGB, w, h), owner(std::move(storage)),
          bytes(static_cast<juce::uint8*>(data)), stride(rowBytes) {
        static_assert(JUCE_LITTLE_ENDIAN && sizeof(juce::PixelARGB)==4);
    }
    void initialiseBitmapData(juce::Image::BitmapData& dst, int x, int y,
                              juce::Image::BitmapData::ReadWriteMode mode) override {
        const size_t offset=size_t(y)*stride+4*x;
        dst.data=bytes+offset;
        dst.size=size_t(height)*stride-offset;
        dst.pixelFormat=pixelFormat;
        dst.lineStride=stride;
        dst.pixelStride=4;
        if (mode!=juce::Image::BitmapData::readOnly) sendDataChangeMessage();
    }
    std::unique_ptr<juce::LowLevelGraphicsContext> createLowLevelContext() override {
        return std::make_unique<juce::LowLevelGraphicsSoftwareRenderer>(juce::Image(*this));
    }
    std::unique_ptr<juce::ImageType> createType() const override {
        return std::make_unique<juce::SoftwareImageType>();
    }
    Ptr clone() override {
        juce::Image copy(pixelFormat,width,height,false,juce::SoftwareImageType());
        juce::Image::BitmapData dest(copy,juce::Image::BitmapData::writeOnly);
        for (int y=0;y<height;++y) std::memcpy(dest.getLinePointer(y),bytes+y*stride,4*width);
        return copy.getPixelData();
    }
};
} // namespace mud::host::shader
