/* Thin Linux X11 embedded child-view shim for pkg/mud_ui (ZERO JUCE).
 * - Creates an X11 child Window inside the DAW's X11 parent Window.
 * - Exposes ConnectionNumber(display) via mud_platform_view_get_fd for CLAP posix-fd integration.
 * - Pumps Expose, ConfigureNotify, ButtonPress/Release, MotionNotify, and KeyPress cleanly in tick().
 * - Blits premultiplied RGBA8 via XPutImage (handling BGRA/XRGB/byte-order cleanly). */

#if defined(__linux__)

#include <X11/Xlib.h>
#include <X11/Xutil.h>
#include <X11/keysym.h>

#include "mud_platform_view.h"
#include "vulkan_shader.h"
#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

struct MudPlatformView {
    uint64_t ui_handle;
    MudUiApi api;
    uint32_t logical_w;
    uint32_t logical_h;
    double   scale;
    uint32_t target_fps;
    void   (*on_before_tick)(void*);
    void*    tick_ctx;

    char     class_name[96];
    Display* display;
    int      screen;
    Window   window;
    GC       gc;
    Visual*  visual;
    int      depth;
    int      attached;
    int      has_frame;

    uint8_t* rgba_buf;
    uint8_t* ximg_buf;
    XImage*  ximage;
    size_t   buf_cap;
    uint32_t buf_w;
    uint32_t buf_h;
    Time     last_click_time;
    int32_t  click_count;
};

static uint32_t mud_x11_mods(unsigned int state) {
    uint32_t m = 0;
    if (state & ShiftMask)   m |= MUD_UI_MOD_SHIFT;
    if (state & ControlMask) m |= MUD_UI_MOD_CTRL;
    if (state & Mod1Mask)    m |= MUD_UI_MOD_ALT;
    if (state & Mod4Mask)    m |= MUD_UI_MOD_META;
    return m;
}

static int32_t mud_x11_translate_keysym(KeySym ks) {
    switch (ks) {
        case XK_Return:
        case XK_KP_Enter: return MUD_UI_KEY_ENTER;
        case XK_Escape:   return MUD_UI_KEY_ESCAPE;
        case XK_BackSpace:return MUD_UI_KEY_BACKSPACE;
        case XK_Delete:   return MUD_UI_KEY_DELETE;
        case XK_Tab:      return MUD_UI_KEY_TAB;
        case XK_space:    return MUD_UI_KEY_SPACE;
        case XK_Left:     return MUD_UI_KEY_LEFT;
        case XK_Right:    return MUD_UI_KEY_RIGHT;
        case XK_Up:       return MUD_UI_KEY_UP;
        case XK_Down:     return MUD_UI_KEY_DOWN;
        case XK_Home:     return MUD_UI_KEY_HOME;
        case XK_End:      return MUD_UI_KEY_END;
        case XK_Page_Up:  return MUD_UI_KEY_PAGE_UP;
        case XK_Page_Down:return MUD_UI_KEY_PAGE_DOWN;
        default:
            if (ks >= 32 && ks < 127) return (int32_t)ks;
            return MUD_UI_KEY_NONE;
    }
}

static void mud_x11_pack_pixels(const MudPlatformView* st, const uint8_t* rgba, uint8_t* dst, size_t count) {
    const int rgb_order = (st->visual && st->visual->red_mask == 0x000000ffUL);
    const int msb_first = (st->ximage && st->ximage->byte_order == MSBFirst);
    for (size_t i = 0; i < count; ++i) {
        const size_t off = i * 4u;
        const uint8_t r = rgba[off + 0u];
        const uint8_t g = rgba[off + 1u];
        const uint8_t b = rgba[off + 2u];
        const uint8_t a = rgba[off + 3u];
        if (msb_first) {
            dst[off + 0u] = a;
            dst[off + 1u] = r;
            dst[off + 2u] = g;
            dst[off + 3u] = b;
        } else if (rgb_order) {
            dst[off + 0u] = r;
            dst[off + 1u] = g;
            dst[off + 2u] = b;
            dst[off + 3u] = a;
        } else {
            /* Standard little-endian X11 TrueColor BGRA / BGRX */
            dst[off + 0u] = b;
            dst[off + 1u] = g;
            dst[off + 2u] = r;
            dst[off + 3u] = a;
        }
    }
}

static void mud_x11_present(MudPlatformView* st) {
    if (!st || !st->display || !st->window || !st->gc || !st->ximage || !st->has_frame) return;
    XPutImage(st->display, st->window, st->gc, st->ximage, 0, 0, 0, 0, st->buf_w, st->buf_h);
    XFlush(st->display);
}

static void mud_x11_pump_events(MudPlatformView* st) {
    if (!st || !st->display || !st->window) return;
    const double inv = st->scale > 0.0 ? (1.0 / st->scale) : 1.0;

    while (XPending(st->display) > 0) {
        XEvent xev;
        XNextEvent(st->display, &xev);
        if (xev.xany.window != st->window) continue;

        switch (xev.type) {
            case Expose:
                if (xev.xexpose.count == 0) mud_x11_present(st);
                break;
            case ConfigureNotify: {
                const uint32_t lw = xev.xconfigure.width > 0
                    ? (uint32_t)llround((double)xev.xconfigure.width * inv) : 1u;
                const uint32_t lh = xev.xconfigure.height > 0
                    ? (uint32_t)llround((double)xev.xconfigure.height * inv) : 1u;
                if (lw != st->logical_w || lh != st->logical_h) {
                    st->logical_w = lw;
                    st->logical_h = lh;
                    if (st->ui_handle && st->api.set_size) st->api.set_size(st->ui_handle, lw, lh);
                }
                break;
            }
            case ButtonPress:
            case ButtonRelease: {
                if (!st->ui_handle || !st->api.mouse_event) break;
                MudUiMouseEvent ev;
                memset(&ev, 0, sizeof(ev));
                ev.x = (double)xev.xbutton.x * inv;
                ev.y = (double)xev.xbutton.y * inv;
                ev.mods = mud_x11_mods(xev.xbutton.state);
                ev.clicks = 1;
                if (xev.type == ButtonPress && (xev.xbutton.button == Button4 || xev.xbutton.button == Button5)) {
                    ev.kind = MUD_UI_MOUSE_WHEEL;
                    ev.wheel_dy = (xev.xbutton.button == Button4) ? 1.0 : -1.0;
                } else if (xev.xbutton.button == Button1 || xev.xbutton.button == Button2 || xev.xbutton.button == Button3) {
                    ev.kind = (xev.type == ButtonPress) ? MUD_UI_MOUSE_DOWN : MUD_UI_MOUSE_UP;
                    ev.button = (xev.xbutton.button == Button3) ? MUD_UI_BUTTON_RIGHT
                              : (xev.xbutton.button == Button2) ? MUD_UI_BUTTON_MIDDLE
                              : MUD_UI_BUTTON_LEFT;
                    if (xev.type == ButtonPress && xev.xbutton.button == Button1) {
                        if (xev.xbutton.time - st->last_click_time <= 350u) st->click_count += 1;
                        else st->click_count = 1;
                        st->last_click_time = xev.xbutton.time;
                        ev.clicks = st->click_count;
                    }
                } else {
                    break;
                }
                st->api.mouse_event(st->ui_handle, &ev);
                break;
            }
            case MotionNotify: {
                if (!st->ui_handle || !st->api.mouse_event) break;
                MudUiMouseEvent ev;
                memset(&ev, 0, sizeof(ev));
                ev.kind = MUD_UI_MOUSE_MOVE;
                ev.button = MUD_UI_BUTTON_LEFT;
                ev.x = (double)xev.xmotion.x * inv;
                ev.y = (double)xev.xmotion.y * inv;
                ev.mods = mud_x11_mods(xev.xmotion.state);
                st->api.mouse_event(st->ui_handle, &ev);
                break;
            }
            case LeaveNotify: {
                if (!st->ui_handle || !st->api.mouse_event) break;
                MudUiMouseEvent ev;
                memset(&ev, 0, sizeof(ev));
                ev.kind = MUD_UI_MOUSE_LEAVE;
                st->api.mouse_event(st->ui_handle, &ev);
                break;
            }
            case KeyPress: {
                if (!st->ui_handle || !st->api.key_event) break;
                char text[32];
                KeySym ks = NoSymbol;
                int n = XLookupString(&xev.xkey, text, (int)sizeof(text), &ks, NULL);
                MudUiKeyEvent ev;
                memset(&ev, 0, sizeof(ev));
                ev.kind = MUD_UI_KEY_EVENT_DOWN;
                ev.key_code = mud_x11_translate_keysym(ks);
                ev.mods = mud_x11_mods(xev.xkey.state);
                if (n > 0) {
                    if (n > 32) n = 32;
                    memcpy(ev.text_utf8, text, (size_t)n);
                    ev.text_len = (uint32_t)n;
                }
                st->api.key_event(st->ui_handle, &ev);
                break;
            }
            default:
                break;
        }
    }
}

static MudUiApi mud_x11_resolve_api(const MudUiApi* user_api) {
    MudUiApi a;
    memset(&a, 0, sizeof(a));
    if (user_api) a = *user_api;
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

MudPlatformView* mud_platform_view_create(const MudPlatformViewConfig* cfg) {
    if (!cfg) return NULL;
    Display* dpy = XOpenDisplay(NULL);
    if (!dpy) return NULL;
    MudPlatformView* st = (MudPlatformView*)calloc(1, sizeof(MudPlatformView));
    if (!st) { XCloseDisplay(dpy); return NULL; }
    st->ui_handle = cfg->ui_handle;
    st->api = mud_x11_resolve_api(cfg->api);
    st->logical_w = cfg->initial_width ? cfg->initial_width : 640u;
    st->logical_h = cfg->initial_height ? cfg->initial_height : 336u;
    st->scale = cfg->initial_scale > 0.0 ? cfg->initial_scale : 1.0;
    st->target_fps = cfg->target_fps ? cfg->target_fps : 60u;
    st->on_before_tick = cfg->on_before_tick;
    st->tick_ctx = cfg->tick_ctx;
    st->display = dpy;
    st->screen = DefaultScreen(dpy);
    st->visual = DefaultVisual(dpy, st->screen);
    st->depth = DefaultDepth(dpy, st->screen);
    snprintf(st->class_name, sizeof(st->class_name), "MudX11View_%s", cfg->plugin_id ? cfg->plugin_id : "Plugin");
    return st;
}

void mud_platform_view_destroy(MudPlatformView* view) {
    if (!view) return;
    mud_platform_view_detach(view);
    if (view->ximage) {
        view->ximage->data = NULL;
        XDestroyImage(view->ximage);
        view->ximage = NULL;
    }
    if (view->display) {
        XCloseDisplay(view->display);
        view->display = NULL;
    }
    free(view->rgba_buf);
    free(view->ximg_buf);
    free(view);
}

int32_t mud_platform_view_attach(MudPlatformView* view, void* parent_handle) {
    if (!view || !view->display || !parent_handle) return 0;
    mud_platform_view_detach(view);
    Window parent = (Window)(uintptr_t)parent_handle;
    const unsigned int pw = (unsigned int)llround((double)view->logical_w * view->scale);
    const unsigned int ph = (unsigned int)llround((double)view->logical_h * view->scale);

    XSetWindowAttributes swa;
    memset(&swa, 0, sizeof(swa));
    swa.event_mask = ExposureMask | StructureNotifyMask | ButtonPressMask | ButtonReleaseMask |
                     PointerMotionMask | KeyPressMask | KeyReleaseMask | EnterWindowMask |
                     LeaveWindowMask | FocusChangeMask;
    view->window = XCreateWindow(
        view->display, parent, 0, 0, pw > 0 ? pw : 1u, ph > 0 ? ph : 1u,
        0, view->depth, InputOutput, view->visual, CWEventMask, &swa
    );
    if (!view->window) return 0;
    view->gc = XCreateGC(view->display, view->window, 0, NULL);
    XMapWindow(view->display, view->window);
    XFlush(view->display);
    view->attached = 1;
    mud_platform_view_tick(view);
    return 1;
}

void mud_platform_view_detach(MudPlatformView* view) {
    if (!view || !view->display) return;
    view->attached = 0;
    if (view->gc) {
        XFreeGC(view->display, view->gc);
        view->gc = NULL;
    }
    if (view->window) {
        XDestroyWindow(view->display, view->window);
        XFlush(view->display);
        view->window = 0;
    }
}

void mud_platform_view_set_size(MudPlatformView* view, uint32_t width, uint32_t height) {
    if (!view || width == 0 || height == 0) return;
    view->logical_w = width;
    view->logical_h = height;
    if (view->ui_handle && view->api.set_size) view->api.set_size(view->ui_handle, width, height);
    if (view->display && view->window) {
        const unsigned int pw = (unsigned int)llround((double)width * view->scale);
        const unsigned int ph = (unsigned int)llround((double)height * view->scale);
        XResizeWindow(view->display, view->window, pw > 0 ? pw : 1u, ph > 0 ? ph : 1u);
        XFlush(view->display);
    }
    mud_platform_view_tick(view);
}

void mud_platform_view_set_scale(MudPlatformView* view, double scale) {
    if (!view || scale <= 0.0) return;
    view->scale = scale;
    if (view->ui_handle && view->api.set_scale) view->api.set_scale(view->ui_handle, scale);
    mud_platform_view_tick(view);
}

void mud_platform_view_show(MudPlatformView* view) {
    if (view && view->display && view->window) { XMapWindow(view->display, view->window); XFlush(view->display); }
}

void mud_platform_view_hide(MudPlatformView* view) {
    if (view && view->display && view->window) { XUnmapWindow(view->display, view->window); XFlush(view->display); }
}

void mud_platform_view_tick(MudPlatformView* view) {
    if (!view) return;
    mud_x11_pump_events(view);
    if (!view->ui_handle || !view->api.tick_and_render) return;
    if (view->on_before_tick) view->on_before_tick(view->tick_ctx);

    const uint32_t pw = (uint32_t)llround((double)view->logical_w * view->scale);
    const uint32_t ph = (uint32_t)llround((double)view->logical_h * view->scale);
    const uint32_t w = pw > 0 ? pw : 1u;
    const uint32_t h = ph > 0 ? ph : 1u;
    const size_t need = (size_t)w * (size_t)h * 4u;
    if (need > view->buf_cap || !view->ximage || view->buf_w != w || view->buf_h != h) {
        if (view->ximage) {
            view->ximage->data = NULL;
            XDestroyImage(view->ximage);
            view->ximage = NULL;
        }
        uint8_t* r = (uint8_t*)realloc(view->rgba_buf, need);
        uint8_t* x = (uint8_t*)realloc(view->ximg_buf, need);
        if (!r || !x) {
            if (r) view->rgba_buf = r;
            if (x) view->ximg_buf = x;
            return;
        }
        view->rgba_buf = r;
        view->ximg_buf = x;
        view->buf_cap = need;
        view->ximage = XCreateImage(
            view->display, view->visual, (unsigned int)view->depth,
            ZPixmap, 0, (char*)view->ximg_buf, w, h, 32, (int)(w * 4u)
        );
    }
    MudUiDirtyRect dirty;
    memset(&dirty, 0, sizeof(dirty));
    if (view->api.tick_and_render(view->ui_handle, view->rgba_buf, need, w, h, &dirty) && dirty.changed) {
        mud_x11_pack_pixels(view, view->rgba_buf, view->ximg_buf, (size_t)w * (size_t)h);
        view->buf_w = w;
        view->buf_h = h;
        view->has_frame = 1;
        mud_x11_present(view);
    }
}

int32_t mud_platform_view_push_shader_frame(
    MudPlatformView* view,
    uint32_t         shader_index,
    const uint8_t*   pixels,
    size_t           pixels_len,
    uint32_t         width,
    uint32_t         height,
    int32_t          pixel_format
) {
    if (!view || !view->ui_handle || !view->api.set_shader_frame || !pixels || width == 0u || height == 0u) {
        return 0;
    }
    view->api.set_shader_frame(view->ui_handle, shader_index, pixels, pixels_len, width, height, pixel_format);
    return 1;
}

int mud_platform_view_get_fd(const MudPlatformView* view) {
    return (view && view->display) ? ConnectionNumber(view->display) : -1;
}

void* mud_platform_view_get_native_handle(const MudPlatformView* view) {
    return view ? (void*)(uintptr_t)view->window : NULL;
}

const char* mud_platform_view_get_class_name(const MudPlatformView* view) {
    return view ? view->class_name : "";
}

#endif /* __linux__ */
