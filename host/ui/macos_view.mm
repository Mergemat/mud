// Thin macOS NSView embedded child-view shim for pkg/mud_ui (ZERO JUCE).
// - Dynamically registers a collision-free NSView subclass per plugin via objc_allocateClassPair
//   so multiple MUD plugins loaded in Logic Pro / AU / CLAP hosts never collide on ObjC class names.
// - Blits pkg/mud_ui's premultiplied RGBA8 HiDPI framebuffer via CoreGraphics with zero copies.
// - Includes a zero-JUCE Metal shader runner feeding BGRA8 frames into mud_ui_set_shader_frame.

#import <Cocoa/Cocoa.h>
#import <Metal/Metal.h>
#import <objc/runtime.h>
#import <objc/message.h>

#include "mud_platform_view.h"
#include <atomic>
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <mutex>
#include <string>
#include <vector>

struct MudPlatformView {
    uint64_t ui_handle = 0;
    MudUiApi api {};
    uint32_t logical_w = 640;
    uint32_t logical_h = 336;
    double   scale = 1.0;
    uint32_t target_fps = 60;
    void   (*on_before_tick)(void*) = nullptr;
    void*    tick_ctx = nullptr;

    std::string class_name;
    NSView*     ns_view = nil;
    NSTimer*    timer = nil;
    NSTrackingArea* tracking = nil;
    CGColorSpaceRef color_space = nullptr;

    std::vector<uint8_t> rgba_buf;
    uint32_t buf_w = 0;
    uint32_t buf_h = 0;
    bool     has_frame = false;
    bool     attached = false;
};

static constexpr const char* kStateIvarName = "_mudViewState";

static MudPlatformView* mud_get_state(id self) {
    Ivar ivar = class_getInstanceVariable(object_getClass(self), kStateIvarName);
    if (!ivar) return nullptr;
    void* ptr = nullptr;
    std::memcpy(&ptr, reinterpret_cast<const char*>(self) + ivar_getOffset(ivar), sizeof(ptr));
    return static_cast<MudPlatformView*>(ptr);
}

static void mud_set_state(id self, MudPlatformView* state) {
    Ivar ivar = class_getInstanceVariable(object_getClass(self), kStateIvarName);
    if (!ivar) return;
    void* ptr = state;
    std::memcpy(reinterpret_cast<char*>(self) + ivar_getOffset(ivar), &ptr, sizeof(ptr));
}

static uint32_t mud_translate_mods(NSEventModifierFlags flags) {
    uint32_t m = 0;
    if (flags & NSEventModifierFlagShift)   m |= MUD_UI_MOD_SHIFT;
    if (flags & NSEventModifierFlagControl) m |= MUD_UI_MOD_CTRL;
    if (flags & NSEventModifierFlagOption)  m |= MUD_UI_MOD_ALT;
    if (flags & NSEventModifierFlagCommand) m |= MUD_UI_MOD_META;
    return m;
}

static int32_t mud_translate_key(NSEvent* event) {
    const unsigned short kc = [event keyCode];
    switch (kc) {
        case 36:  case 76: return MUD_UI_KEY_ENTER;
        case 53:  return MUD_UI_KEY_ESCAPE;
        case 51:  return MUD_UI_KEY_BACKSPACE;
        case 117: return MUD_UI_KEY_DELETE;
        case 48:  return MUD_UI_KEY_TAB;
        case 49:  return MUD_UI_KEY_SPACE;
        case 123: return MUD_UI_KEY_LEFT;
        case 124: return MUD_UI_KEY_RIGHT;
        case 126: return MUD_UI_KEY_UP;
        case 125: return MUD_UI_KEY_DOWN;
        case 115: return MUD_UI_KEY_HOME;
        case 119: return MUD_UI_KEY_END;
        case 116: return MUD_UI_KEY_PAGE_UP;
        case 121: return MUD_UI_KEY_PAGE_DOWN;
        default: break;
    }
    NSString* chars = [event charactersIgnoringModifiers];
    if (chars && [chars length] > 0) {
        unichar ch = [chars characterAtIndex:0];
        if (ch >= 32 && ch < 127) return static_cast<int32_t>(ch);
    }
    return MUD_UI_KEY_NONE;
}

static void mud_dispatch_mouse(id self, NSEvent* event, int32_t kind, int32_t button) {
    MudPlatformView* st = mud_get_state(self);
    if (!st || !st->ui_handle || !st->api.mouse_event) return;
    NSView* v = static_cast<NSView*>(self);
    NSPoint pt = [v convertPoint:[event locationInWindow] fromView:nil];
    MudUiMouseEvent ev {};
    ev.kind = kind;
    ev.button = button;
    ev.x = pt.x;
    ev.y = pt.y;
    ev.clicks = (kind == MUD_UI_MOUSE_DOWN) ? static_cast<int32_t>([event clickCount]) : 1;
    ev.mods = mud_translate_mods([event modifierFlags]);
    if (kind == MUD_UI_MOUSE_WHEEL) {
        ev.wheel_dx = [event scrollingDeltaX];
        ev.wheel_dy = [event scrollingDeltaY];
    }
    if (st->api.mouse_event(st->ui_handle, &ev)) {
        mud_platform_view_tick(st);
    }
}

// --- Dynamic NSView IMPs ---

static BOOL imp_isFlipped(id, SEL) { return YES; }
static BOOL imp_isOpaque(id, SEL) { return YES; }
static BOOL imp_acceptsFirstResponder(id, SEL) { return YES; }

static void imp_drawRect(id self, SEL, NSRect) {
    MudPlatformView* st = mud_get_state(self);
    if (!st || !st->has_frame || st->buf_w == 0 || st->buf_h == 0 || st->rgba_buf.empty()) return;
    NSGraphicsContext* gctx = [NSGraphicsContext currentContext];
    if (!gctx) return;
    CGContextRef ctx = [gctx CGContext];
    if (!ctx) return;

    const size_t bytes_per_row = static_cast<size_t>(st->buf_w) * 4u;
    const size_t byte_len = bytes_per_row * static_cast<size_t>(st->buf_h);
    if (st->rgba_buf.size() < byte_len) return;

    CGDataProviderRef prov = CGDataProviderCreateWithData(nullptr, st->rgba_buf.data(), byte_len, nullptr);
    if (!prov) return;

    const CGBitmapInfo info = static_cast<CGBitmapInfo>(kCGBitmapByteOrderDefault) |
                              static_cast<CGBitmapInfo>(kCGImageAlphaPremultipliedLast);
    CGImageRef img = CGImageCreate(
        st->buf_w, st->buf_h, 8, 32, bytes_per_row,
        st->color_space, info, prov, nullptr, false, kCGRenderingIntentDefault
    );
    CGDataProviderRelease(prov);
    if (!img) return;

    NSRect bounds = [static_cast<NSView*>(self) bounds];
    CGContextSaveGState(ctx);
    // NSView is flipped (top-left origin); flip CGContext so CGImage draws right-side up.
    CGContextTranslateCTM(ctx, 0.0, bounds.size.height);
    CGContextScaleCTM(ctx, 1.0, -1.0);
    CGContextSetInterpolationQuality(ctx, kCGInterpolationNone);
    CGContextDrawImage(ctx, CGRectMake(0.0, 0.0, bounds.size.width, bounds.size.height), img);
    CGContextRestoreGState(ctx);
    CGImageRelease(img);
}

static void imp_setFrameSize(id self, SEL _cmd, NSSize newSize) {
    struct objc_super sup { self, [NSView class] };
    reinterpret_cast<void (*)(struct objc_super*, SEL, NSSize)>(objc_msgSendSuper)(&sup, _cmd, newSize);
    MudPlatformView* st = mud_get_state(self);
    if (!st) return;
    const uint32_t w = newSize.width > 1.0 ? static_cast<uint32_t>(std::lround(newSize.width)) : 1u;
    const uint32_t h = newSize.height > 1.0 ? static_cast<uint32_t>(std::lround(newSize.height)) : 1u;
    if (w != st->logical_w || h != st->logical_h) {
        st->logical_w = w;
        st->logical_h = h;
        if (st->ui_handle && st->api.set_size) st->api.set_size(st->ui_handle, w, h);
        mud_platform_view_tick(st);
    }
}

static void imp_viewDidChangeBackingProperties(id self, SEL _cmd) {
    struct objc_super sup { self, [NSView class] };
    reinterpret_cast<void (*)(struct objc_super*, SEL)>(objc_msgSendSuper)(&sup, _cmd);
    MudPlatformView* st = mud_get_state(self);
    if (!st) return;
    NSWindow* win = [static_cast<NSView*>(self) window];
    const double s = win ? static_cast<double>([win backingScaleFactor]) : 1.0;
    if (s > 0.0 && std::fabs(s - st->scale) > 1e-4) {
        mud_platform_view_set_scale(st, s);
    }
}

static void imp_updateTrackingAreas(id self, SEL _cmd) {
    struct objc_super sup { self, [NSView class] };
    reinterpret_cast<void (*)(struct objc_super*, SEL)>(objc_msgSendSuper)(&sup, _cmd);
    MudPlatformView* st = mud_get_state(self);
    if (!st) return;
    NSView* v = static_cast<NSView*>(self);
    if (st->tracking) {
        [v removeTrackingArea:st->tracking];
        [st->tracking release];
        st->tracking = nil;
    }
    const NSTrackingAreaOptions opts =
        NSTrackingMouseMoved | NSTrackingMouseEnteredAndExited |
        NSTrackingActiveInKeyWindow | NSTrackingInVisibleRect;
    st->tracking = [[NSTrackingArea alloc] initWithRect:[v bounds] options:opts owner:v userInfo:nil];
    [v addTrackingArea:st->tracking];
}

static void imp_mouseDown(id self, SEL, NSEvent* e) {
    [[static_cast<NSView*>(self) window] makeFirstResponder:static_cast<NSView*>(self)];
    mud_dispatch_mouse(self, e, MUD_UI_MOUSE_DOWN, MUD_UI_BUTTON_LEFT);
}
static void imp_mouseDragged(id self, SEL, NSEvent* e)      { mud_dispatch_mouse(self, e, MUD_UI_MOUSE_MOVE,  MUD_UI_BUTTON_LEFT); }
static void imp_mouseUp(id self, SEL, NSEvent* e)           { mud_dispatch_mouse(self, e, MUD_UI_MOUSE_UP,    MUD_UI_BUTTON_LEFT); }
static void imp_rightMouseDown(id self, SEL, NSEvent* e)    { mud_dispatch_mouse(self, e, MUD_UI_MOUSE_DOWN,  MUD_UI_BUTTON_RIGHT); }
static void imp_rightMouseUp(id self, SEL, NSEvent* e)      { mud_dispatch_mouse(self, e, MUD_UI_MOUSE_UP,    MUD_UI_BUTTON_RIGHT); }
static void imp_mouseMoved(id self, SEL, NSEvent* e)        { mud_dispatch_mouse(self, e, MUD_UI_MOUSE_MOVE,  MUD_UI_BUTTON_LEFT); }
static void imp_mouseExited(id self, SEL, NSEvent* e)       { mud_dispatch_mouse(self, e, MUD_UI_MOUSE_LEAVE, MUD_UI_BUTTON_LEFT); }
static void imp_scrollWheel(id self, SEL, NSEvent* e)       { mud_dispatch_mouse(self, e, MUD_UI_MOUSE_WHEEL, MUD_UI_BUTTON_LEFT); }

static void imp_keyDown(id self, SEL, NSEvent* event) {
    MudPlatformView* st = mud_get_state(self);
    if (!st || !st->ui_handle || !st->api.key_event) return;
    MudUiKeyEvent ev {};
    ev.kind = MUD_UI_KEY_EVENT_DOWN;
    ev.key_code = mud_translate_key(event);
    ev.mods = mud_translate_mods([event modifierFlags]);
    NSString* chars = [event characters];
    if (chars && [chars length] > 0) {
        const char* utf8 = [chars UTF8String];
        if (utf8) {
            size_t len = std::strlen(utf8);
            if (len > sizeof(ev.text_utf8)) len = sizeof(ev.text_utf8);
            std::memcpy(ev.text_utf8, utf8, len);
            ev.text_len = static_cast<uint32_t>(len);
        }
    }
    if (st->api.key_event(st->ui_handle, &ev)) {
        mud_platform_view_tick(st);
    }
}

static void imp_onTimerTick(id self, SEL, NSTimer*) {
    MudPlatformView* st = mud_get_state(self);
    if (st && st->attached) mud_platform_view_tick(st);
}

static Class mud_register_unique_view_class(const char* plugin_id, std::string& out_name) {
    static std::mutex reg_mutex;
    static std::atomic<uint64_t> seq { 1 };
    std::lock_guard<std::mutex> lock(reg_mutex);

    std::string clean;
    if (plugin_id) {
        for (const char* p = plugin_id; *p && clean.size() < 40; ++p) {
            const char c = *p;
            const bool ok = (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || (c >= '0' && c <= '9');
            clean.push_back(ok ? c : '_');
        }
    }
    if (clean.empty()) clean = "Plugin";

    for (int attempt = 0; attempt < 256; ++attempt) {
        const uint64_t id = seq.fetch_add(1, std::memory_order_relaxed);
        char buf[96];
        std::snprintf(buf, sizeof(buf), "MudView_%s_%llu", clean.c_str(), static_cast<unsigned long long>(id));
        if (objc_lookUpClass(buf) != Nil) continue;

        Class cls = objc_allocateClassPair([NSView class], buf, 0);
        if (!cls) continue;

        class_addIvar(cls, kStateIvarName, sizeof(void*), static_cast<uint8_t>(std::log2(sizeof(void*))), "^v");
        class_addMethod(cls, @selector(isFlipped), reinterpret_cast<IMP>(imp_isFlipped), "B@:");
        class_addMethod(cls, @selector(isOpaque), reinterpret_cast<IMP>(imp_isOpaque), "B@:");
        class_addMethod(cls, @selector(acceptsFirstResponder), reinterpret_cast<IMP>(imp_acceptsFirstResponder), "B@:");
        class_addMethod(cls, @selector(drawRect:), reinterpret_cast<IMP>(imp_drawRect), "v@:{CGRect={CGPoint=dd}{CGSize=dd}}");
        class_addMethod(cls, @selector(setFrameSize:), reinterpret_cast<IMP>(imp_setFrameSize), "v@:{CGSize=dd}");
        class_addMethod(cls, @selector(viewDidChangeBackingProperties), reinterpret_cast<IMP>(imp_viewDidChangeBackingProperties), "v@:");
        class_addMethod(cls, @selector(updateTrackingAreas), reinterpret_cast<IMP>(imp_updateTrackingAreas), "v@:");
        class_addMethod(cls, @selector(mouseDown:), reinterpret_cast<IMP>(imp_mouseDown), "v@:@");
        class_addMethod(cls, @selector(mouseDragged:), reinterpret_cast<IMP>(imp_mouseDragged), "v@:@");
        class_addMethod(cls, @selector(mouseUp:), reinterpret_cast<IMP>(imp_mouseUp), "v@:@");
        class_addMethod(cls, @selector(rightMouseDown:), reinterpret_cast<IMP>(imp_rightMouseDown), "v@:@");
        class_addMethod(cls, @selector(rightMouseUp:), reinterpret_cast<IMP>(imp_rightMouseUp), "v@:@");
        class_addMethod(cls, @selector(mouseMoved:), reinterpret_cast<IMP>(imp_mouseMoved), "v@:@");
        class_addMethod(cls, @selector(mouseExited:), reinterpret_cast<IMP>(imp_mouseExited), "v@:@");
        class_addMethod(cls, @selector(scrollWheel:), reinterpret_cast<IMP>(imp_scrollWheel), "v@:@");
        class_addMethod(cls, @selector(keyDown:), reinterpret_cast<IMP>(imp_keyDown), "v@:@");
        class_addMethod(cls, @selector(mudOnTimerTick:), reinterpret_cast<IMP>(imp_onTimerTick), "v@:@");
        objc_registerClassPair(cls);
        out_name = buf;
        return cls;
    }
    return Nil;
}

static MudUiApi mud_resolve_api(const MudUiApi* user_api) {
    MudUiApi a {};
    if (user_api) {
        a = *user_api;
    }
#ifndef MUD_PLATFORM_VIEW_NO_DIRECT_UI_LINK
    if (!a.get_size)         a.get_size = mud_ui_get_size;
    if (!a.set_size)         a.set_size = mud_ui_set_size;
    if (!a.set_scale)        a.set_scale = mud_ui_set_scale;
    if (!a.mouse_event)      a.mouse_event = mud_ui_mouse_event;
    if (!a.key_event)        a.key_event = mud_ui_key_event;
    if (!a.tick_and_render)  a.tick_and_render = mud_ui_tick_and_render;
    if (!a.set_shader_frame) a.set_shader_frame = mud_ui_set_shader_frame;
#endif
    return a;
}

// --- Public mud_platform_view_* API ---

extern "C" {

MudPlatformView* mud_platform_view_create(const MudPlatformViewConfig* cfg) {
    if (!cfg) return nullptr;
    @autoreleasepool {
        auto* st = new MudPlatformView();
        st->ui_handle = cfg->ui_handle;
        st->api = mud_resolve_api(cfg->api);
        st->logical_w = cfg->initial_width ? cfg->initial_width : 640u;
        st->logical_h = cfg->initial_height ? cfg->initial_height : 336u;
        st->scale = cfg->initial_scale > 0.0 ? cfg->initial_scale : 1.0;
        st->target_fps = cfg->target_fps ? cfg->target_fps : 60u;
        st->on_before_tick = cfg->on_before_tick;
        st->tick_ctx = cfg->tick_ctx;
        st->color_space = CGColorSpaceCreateDeviceRGB();

        Class cls = mud_register_unique_view_class(cfg->plugin_id, st->class_name);
        if (!cls) {
            CGColorSpaceRelease(st->color_space);
            delete st;
            return nullptr;
        }
        NSRect frame = NSMakeRect(0.0, 0.0, st->logical_w, st->logical_h);
        st->ns_view = [[cls alloc] initWithFrame:frame];
        if (!st->ns_view) {
            CGColorSpaceRelease(st->color_space);
            delete st;
            return nullptr;
        }
        [st->ns_view setAutoresizingMask:(NSViewWidthSizable | NSViewHeightSizable)];
        mud_set_state(st->ns_view, st);
        return st;
    }
}

void mud_platform_view_destroy(MudPlatformView* view) {
    if (!view) return;
    @autoreleasepool {
        mud_platform_view_detach(view);
        if (view->ns_view) {
            if (view->tracking) {
                [view->ns_view removeTrackingArea:view->tracking];
                [view->tracking release];
                view->tracking = nil;
            }
            mud_set_state(view->ns_view, nullptr);
            [view->ns_view release];
            view->ns_view = nil;
        }
        if (view->color_space) {
            CGColorSpaceRelease(view->color_space);
            view->color_space = nullptr;
        }
        delete view;
    }
}

int32_t mud_platform_view_attach(MudPlatformView* view, void* parent_handle) {
    if (!view || !view->ns_view || !parent_handle) return 0;
    @autoreleasepool {
        mud_platform_view_detach(view);
        NSView* parent = static_cast<NSView*>(parent_handle);
        [view->ns_view setFrame:NSMakeRect(0.0, 0.0, view->logical_w, view->logical_h)];
        [parent addSubview:view->ns_view];
        view->attached = true;

        if (NSWindow* win = [parent window]) {
            const double s = static_cast<double>([win backingScaleFactor]);
            if (s > 0.0) mud_platform_view_set_scale(view, s);
        }

        const double interval = 1.0 / static_cast<double>(view->target_fps ? view->target_fps : 60u);
        view->timer = [[NSTimer timerWithTimeInterval:interval
                                               target:view->ns_view
                                             selector:@selector(mudOnTimerTick:)
                                             userInfo:nil
                                              repeats:YES] retain];
        [[NSRunLoop mainRunLoop] addTimer:view->timer forMode:NSRunLoopCommonModes];
        mud_platform_view_tick(view);
        return 1;
    }
}

void mud_platform_view_detach(MudPlatformView* view) {
    if (!view) return;
    @autoreleasepool {
        view->attached = false;
        if (view->timer) {
            [view->timer invalidate];
            [view->timer release];
            view->timer = nil;
        }
        if (view->ns_view && [view->ns_view superview]) {
            [view->ns_view removeFromSuperview];
        }
    }
}

void mud_platform_view_set_size(MudPlatformView* view, uint32_t width, uint32_t height) {
    if (!view || width == 0 || height == 0) return;
    @autoreleasepool {
        view->logical_w = width;
        view->logical_h = height;
        if (view->ui_handle && view->api.set_size) {
            view->api.set_size(view->ui_handle, width, height);
        }
        if (view->ns_view) {
            [view->ns_view setFrameSize:NSMakeSize(width, height)];
        }
        mud_platform_view_tick(view);
    }
}

void mud_platform_view_set_scale(MudPlatformView* view, double scale) {
    if (!view || scale <= 0.0) return;
    view->scale = scale;
    if (view->ui_handle && view->api.set_scale) {
        view->api.set_scale(view->ui_handle, scale);
    }
    mud_platform_view_tick(view);
}

void mud_platform_view_show(MudPlatformView* view) {
    if (!view || !view->ns_view) return;
    @autoreleasepool { [view->ns_view setHidden:NO]; }
}

void mud_platform_view_hide(MudPlatformView* view) {
    if (!view || !view->ns_view) return;
    @autoreleasepool { [view->ns_view setHidden:YES]; }
}

void mud_platform_view_tick(MudPlatformView* view) {
    if (!view || !view->ui_handle || !view->api.tick_and_render) return;
    if (view->on_before_tick) view->on_before_tick(view->tick_ctx);
    const uint32_t pw = std::max(1u, static_cast<uint32_t>(std::lround(view->logical_w * view->scale)));
    const uint32_t ph = std::max(1u, static_cast<uint32_t>(std::lround(view->logical_h * view->scale)));
    const size_t need = static_cast<size_t>(pw) * static_cast<size_t>(ph) * 4u;
    if (view->rgba_buf.size() != need) {
        view->rgba_buf.assign(need, 0u);
    }
    MudUiDirtyRect dirty {};
    const int32_t updated = view->api.tick_and_render(
        view->ui_handle, view->rgba_buf.data(), view->rgba_buf.size(), pw, ph, &dirty
    );
    if (updated && dirty.changed) {
        view->buf_w = pw;
        view->buf_h = ph;
        view->has_frame = true;
        if (view->ns_view) {
            @autoreleasepool { [view->ns_view setNeedsDisplay:YES]; }
        }
    }
}

int mud_platform_view_get_fd(const MudPlatformView*) { return -1; }

void* mud_platform_view_get_native_handle(const MudPlatformView* view) {
    return view ? static_cast<void*>(view->ns_view) : nullptr;
}

const char* mud_platform_view_get_class_name(const MudPlatformView* view) {
    return view ? view->class_name.c_str() : "";
}

// --- Zero-JUCE Metal Shader Offscreen Runner (WGSL-translated MSL -> mud_ui_set_shader_frame) ---

struct MudMacShader {
    id<MTLDevice>              device = nil;
    id<MTLCommandQueue>        queue = nil;
    id<MTLRenderPipelineState> pipeline = nil;
    id<MTLTexture>             target = nil;
    uint32_t                   tex_w = 0;
    uint32_t                   tex_h = 0;
    std::vector<uint8_t>       readback;
};

struct alignas(8) MudMetalUniforms {
    float width, height, time, rate;
    uint32_t paramCount, live;
    float rms, peak, correlation, monoLoss, peakHz;
    float params[256];
};

static constexpr const char* kMudMslPrefix = R"METAL(
#include <metal_stdlib>
using namespace metal;
struct MUD {
    float2 resolution;
    float time, rate;
    uint paramCount, live;
    float rms, peak, correlation, monoLoss, peakHz;
    float params[256];
};
vertex float4 mudVertex(uint i [[vertex_id]]) {
    return float4(i == 1 ? 3.0f : -1.0f, i == 2 ? 3.0f : -1.0f, 0.0f, 1.0f);
}
)METAL";

static constexpr const char* kMudMslSuffix = R"METAL(
fragment float4 mudFragment(float4 pos [[position]], constant MUD& u [[buffer(0)]]) {
    float4 c = saturate(mud(pos.xy / u.resolution, u));
    return float4(c.rgb * c.a, c.a);
}
)METAL";

MudMacShader* mud_macos_shader_create(const char* metal_source, size_t source_len) {
    if (!metal_source || source_len == 0) return nullptr;
    @autoreleasepool {
        id<MTLDevice> dev = MTLCreateSystemDefaultDevice();
        if (!dev) return nullptr;
        std::string src(metal_source, source_len);
        const std::string code = (src.rfind("// MUD WGSL v1\n", 0) == 0)
            ? src
            : (std::string(kMudMslPrefix) + src + kMudMslSuffix);
        NSString* ns = [[[NSString alloc] initWithBytes:code.data() length:code.size() encoding:NSUTF8StringEncoding] autorelease];
        if (!ns) { [dev release]; return nullptr; }
        NSError* err = nil;
        id<MTLLibrary> lib = [dev newLibraryWithSource:ns options:nil error:&err];
        if (!lib) { [dev release]; return nullptr; }
        id<MTLFunction> vf = [[lib newFunctionWithName:@"mudVertex"] autorelease];
        id<MTLFunction> ff = [[lib newFunctionWithName:@"mudFragment"] autorelease];
        MTLRenderPipelineDescriptor* desc = [[[MTLRenderPipelineDescriptor alloc] init] autorelease];
        desc.vertexFunction = vf;
        desc.fragmentFunction = ff;
        desc.colorAttachments[0].pixelFormat = MTLPixelFormatBGRA8Unorm;
        id<MTLRenderPipelineState> pso = (vf && ff) ? [dev newRenderPipelineStateWithDescriptor:desc error:&err] : nil;
        [lib release];
        if (!pso) { [dev release]; return nullptr; }
        id<MTLCommandQueue> q = [dev newCommandQueue];
        if (!q) { [pso release]; [dev release]; return nullptr; }
        auto* sh = new MudMacShader();
        sh->device = dev;
        sh->queue = q;
        sh->pipeline = pso;
        return sh;
    }
}

void mud_macos_shader_destroy(MudMacShader* shader) {
    if (!shader) return;
    @autoreleasepool {
        [shader->target release];
        [shader->pipeline release];
        [shader->queue release];
        [shader->device release];
        delete shader;
    }
}

int32_t mud_macos_shader_render(
    MudMacShader*    shader,
    MudPlatformView* view,
    uint32_t         shader_index,
    uint32_t         width,
    uint32_t         height,
    float            time_sec,
    const float*     params,
    uint32_t         param_count
) {
    if (!shader || !view || !view->ui_handle || !view->api.set_shader_frame || width == 0 || height == 0) return 0;
    @autoreleasepool {
        if (!shader->target || shader->tex_w != width || shader->tex_h != height) {
            [shader->target release];
            MTLTextureDescriptor* td = [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:MTLPixelFormatBGRA8Unorm
                                                                                          width:width
                                                                                         height:height
                                                                                      mipmapped:NO];
            td.usage = MTLTextureUsageRenderTarget;
            td.storageMode = MTLStorageModeShared;
            shader->target = [shader->device newTextureWithDescriptor:td];
            if (!shader->target) return 0;
            shader->tex_w = width;
            shader->tex_h = height;
            shader->readback.resize(static_cast<size_t>(width) * static_cast<size_t>(height) * 4u);
        }

        MudMetalUniforms u {};
        u.width = static_cast<float>(width);
        u.height = static_cast<float>(height);
        u.time = time_sec;
        u.rate = 48000.0f;
        u.paramCount = param_count < 256u ? param_count : 256u;
        if (params) {
            for (uint32_t i = 0; i < u.paramCount; ++i) u.params[i] = params[i];
        }

        id<MTLCommandBuffer> cb = [shader->queue commandBuffer];
        MTLRenderPassDescriptor* rp = [MTLRenderPassDescriptor renderPassDescriptor];
        rp.colorAttachments[0].texture = shader->target;
        rp.colorAttachments[0].loadAction = MTLLoadActionClear;
        rp.colorAttachments[0].clearColor = MTLClearColorMake(0.0, 0.0, 0.0, 0.0);
        rp.colorAttachments[0].storeAction = MTLStoreActionStore;

        id<MTLRenderCommandEncoder> enc = [cb renderCommandEncoderWithDescriptor:rp];
        if (!enc) return 0;
        [enc setRenderPipelineState:shader->pipeline];
        [enc setFragmentBytes:&u length:sizeof(u) atIndex:0];
        [enc drawPrimitives:MTLPrimitiveTypeTriangle vertexStart:0 vertexCount:3];
        [enc endEncoding];
        [cb commit];
        [cb waitUntilCompleted];
        if (cb.status != MTLCommandBufferStatusCompleted) return 0;

        [shader->target getBytes:shader->readback.data()
                     bytesPerRow:static_cast<NSUInteger>(width) * 4u
                      fromRegion:MTLRegionMake2D(0, 0, width, height)
                     mipmapLevel:0];
        view->api.set_shader_frame(
            view->ui_handle, shader_index,
            shader->readback.data(), shader->readback.size(),
            width, height, MUD_UI_PIXEL_FORMAT_BGRA8_PREMUL
        );
        return 1;
    }
}

} // extern "C"
