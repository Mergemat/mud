#pragma once

// Image and Mesh are message-thread layers. The compiler has already
// decoded, normalized and bounded all geometry.
namespace mud::host {
class NativeAsset {
    using Uniforms = std::array<float, 64>;
    struct Input {
        float value;
        int slot;
        Input(const var& n, const char* key, float fallback = 0)
            : value(n.getProperty(key, fallback)), slot(n.getProperty(String(key) + "Slot", -1)) {}
        float read(const Uniforms& u, float low = -65536, float high = 65536) const {
            const float x = (slot >= 0 && slot < 64) ? u[size_t(slot)] : value;
            return std::isfinite(x) ? std::clamp(x, low, high) : value;
        }
    };
    struct Vec {
        double x, y, z;
        Vec operator-(Vec v) const { return {x-v.x, y-v.y, z-v.z}; }
        Vec cross(Vec v) const { return {y*v.z-z*v.y, z*v.x-x*v.z, x*v.y-y*v.x}; }
        double dot(Vec v) const { return x*v.x + y*v.y + z*v.z; }
        Vec unit() const {
            double length = std::sqrt(dot(*this));
            return length > 0 ? Vec{x/length, y/length, z/length} : Vec{};
        }
    };
    struct Vertex { Vec model, view, screen; };
    struct Face { int a, b, c; };
    Input offsetX, offsetY, rotate, scale, opacity, rotateX, rotateY, depth, perspective;
    Input lightX, lightY, lightZ, ambient;
    Colour color;
    String fit;
    Image bitmap;
    std::vector<Vertex> vertices;
    std::vector<Face> faces;
    std::vector<float> zBuffer;
    using Pose = std::array<float, 12>;
    Pose previous {};

public:
    NativeAsset(const var& n, Colour ink)
        : offsetX(n, "offsetX"), offsetY(n, "offsetY"), rotate(n, "rotate"),
          scale(n, "scale", 1), opacity(n, "opacity", 1),
          rotateX(n, "rotateX"), rotateY(n, "rotateY"), depth(n, "depth", 1),
          perspective(n, "perspective", .32f), lightX(n, "lightX", -.45f),
          lightY(n, "lightY", .7f), lightZ(n, "lightZ", 1), ambient(n, "ambient", .22f),
          color(ink), fit(n["fit"].toString()) {
        if (n.hasProperty("png")) {
            MemoryOutputStream bytes;
            if (Base64::convertFromBase64(bytes, n["png"].toString()))
                bitmap = ImageFileFormat::loadFrom(bytes.getData(), bytes.getDataSize());
            return;
        }
        const auto& xyz = n["vertices"];
        const auto& indices = n["triangles"];
        for (int i = 0; i < xyz.size(); i += 3)
            vertices.push_back({{double(xyz[i]), double(xyz[i+1]), double(xyz[i+2])}, {}, {}});
        for (int i = 0; i < indices.size(); i += 3)
            faces.push_back({int(indices[i]), int(indices[i+1]), int(indices[i+2])});
    }

    void draw(Graphics& g, Rectangle<float> bounds, const Uniforms& u = {}) {
        const float zoom = scale.read(u, 0, 32), alpha = opacity.read(u, 0, 1);
        if (zoom == 0 || alpha == 0) return;
        Graphics::ScopedSaveState save(g);
        g.reduceClipRegion(bounds.getSmallestIntegerContainer());
        g.setOpacity(alpha);
        g.setImageResamplingQuality(Graphics::highResamplingQuality);
        const float dx = offsetX.read(u), dy = offsetY.read(u), angle = rotate.read(u);
        if (faces.empty()) {
            if (bitmap.isNull()) return;
            const float w = float(bitmap.getWidth()), h = float(bitmap.getHeight());
            float sx = bounds.getWidth()/w, sy = bounds.getHeight()/h;
            if (fit != "stretch") sx = sy = fit == "cover" ? std::max(sx, sy) : std::min(sx, sy);
            auto t = AffineTransform::translation(-w*.5f, -h*.5f).scaled(sx*zoom, sy*zoom)
                .rotated(angle).translated(bounds.getCentreX()+dx, bounds.getCentreY()+dy);
            g.drawImageTransformed(bitmap, t);
        } else {
            const Pose pose {dx, dy, angle, zoom, rotateX.read(u), rotateY.read(u),
                depth.read(u, 0, 8), perspective.read(u, 0, .9f),
                lightX.read(u), lightY.read(u), lightZ.read(u), ambient.read(u, 0, 1)};
            if (bitmap.isNull() || previous != pose) {
                render(bounds.getWidth(), bounds.getHeight(), pose);
                previous = pose;
            }
            g.drawImage(bitmap, bounds);
        }
    }

private:
    void render(double w, double h, const Pose& pose) {
        const auto [dx, dy, angle, zoom, rx, ry, stretch, lens, lx, ly, lz, base] = pose;
        const Vec light = Vec{lx, ly, lz}.unit();
        const double sx = std::sin(double(rx)), cx = std::cos(double(rx));
        const double sy = std::sin(double(ry)), cy = std::cos(double(ry));
        const double sz = std::sin(double(angle)), cz = std::cos(double(angle));
        const double p = lens / std::max(1., double(stretch)), radius = .5 * std::min(w, h) * zoom;
        for (auto& v : vertices) {
            const auto [x, y, z] = v.model;
            const double y1 = cx*y - sx*z*stretch, z1 = sx*y + cx*z*stretch;
            const double x2 = cy*x + sy*z1;
            v.view = {cz*x2 + sz*y1, cz*y1 - sz*x2, cy*z1 - sy*x};
            // z/(1-p*z) is linear in screen space, including at p=0.
            const double k = 1 / (1 - p*v.view.z);
            v.screen = {.5*w + dx + radius*k*v.view.x, .5*h + dy - radius*k*v.view.y, k*v.view.z};
        }

        // Supersample small layers. Reduce resolution on very large layers
        // or unusually high overdraw instead of dropping faces.
        double work = 0;
        for (auto [i,j,k] : faces) {
            const auto a = vertices[i].screen, b = vertices[j].screen, c = vertices[k].screen;
            const double width = std::max({a.x,b.x,c.x}) - std::min({a.x,b.x,c.x});
            const double height = std::max({a.y,b.y,c.y}) - std::min({a.y,b.y,c.y});
            work += std::min(w, width)*std::min(h, height);
        }
        double density = std::min({2., 2048./std::max(w,h), std::sqrt(1048576./(w*h))});
        while (work*density*density > 16777216.) density *= .5;
        const int cols = std::max(1, int(std::round(w*density)));
        const int rows = std::max(1, int(std::round(h*density)));
        if (bitmap.getWidth() != cols || bitmap.getHeight() != rows)
            bitmap = Image(Image::ARGB, cols, rows, true, SoftwareImageType());
        else bitmap.clear(bitmap.getBounds());
        Image::BitmapData pixels(bitmap, Image::BitmapData::writeOnly);
        zBuffer.assign(size_t(rows*cols), -1.e9f);
        for (auto& v : vertices) {
            v.screen.x *= cols/w;
            v.screen.y *= rows/h;
        }
        for (auto [i,j,k] : faces) {
            const auto a = vertices[i].screen, b = vertices[j].screen, c = vertices[k].screen;
            const Vec u = b-a, v = c-a;
            const double area = u.x*v.y - u.y*v.x;
            if (std::abs(area) < 1.e-10) continue;
            const Vec normal = (vertices[j].view-vertices[i].view).cross(vertices[k].view-vertices[i].view).unit();
            // Orient each geometric normal toward the viewer, including
            // when projection makes a silhouette cross the camera axis.
            const double diffuse = std::clamp(normal.dot(light)*(area < 0 ? 1 : -1), 0., 1.);
            const double shade = base + (1.-base)*diffuse;
            auto channel = [shade](uint8 x) { return uint8(std::round(x*shade)); };
            const Colour ink(channel(color.getRed()), channel(color.getGreen()), channel(color.getBlue()), color.getAlpha());
            const int left = int(std::clamp(std::min({a.x,b.x,c.x}), 0., double(cols)));
            const int top = int(std::clamp(std::min({a.y,b.y,c.y}), 0., double(rows)));
            const int right = int(std::ceil(std::clamp(std::max({a.x,b.x,c.x}), 0., double(cols))));
            const int bottom = int(std::ceil(std::clamp(std::max({a.y,b.y,c.y}), 0., double(rows))));
            const auto inv=1.0/area;
            const auto pixel=ink.getPixelARGB();
            for (int y = top; y < bottom; ++y) {
                auto* row=reinterpret_cast<PixelARGB*>(pixels.getLinePointer(y));
                for (int x = left; x < right; ++x) {
                    const double px = x+.5-a.x, py = y+.5-a.y;
                    const double s = (px*v.y-py*v.x)*inv, t = (py*u.x-px*u.y)*inv;
                    if (s < -1.e-9 || t < -1.e-9 || s+t > 1.000000001) continue;
                    const float z = float(a.z + s*u.z + t*v.z);
                    auto& nearest = zBuffer[size_t(y*cols+x)];
                    if (z <= nearest) continue;
                    nearest = z;
                    row[x]=pixel;
                }
            }
        }
    }
};
} // namespace mud::host
