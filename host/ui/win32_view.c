/* Thin Windows HWND embedded child-view shim for pkg/mud_ui (ZERO JUCE).
 * - Registers a unique per-plugin WNDCLASSEXW class.
 * - Creates a WS_CHILD HWND inside the DAW's parent HWND.
 * - Converts premultiplied RGBA8 -> BGRA8 into a top-down 32-bit DIB and blits via StretchDIBits.
 * - Forwards mouse, wheel, keyboard, capture, DPI, timer, and resize events to mud_ui_*. */

#ifdef _WIN32

#ifndef WIN32_LEAN_AND_MEAN
#define WIN32_LEAN_AND_MEAN
#endif
#include <windows.h>
#include <windowsx.h>

#include "mud_platform_view.h"
#include "vulkan_shader.h"
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define MUD_WIN_TIMER_ID 1u

struct MudPlatformView {
    uint64_t ui_handle;
    MudUiApi api;
    uint32_t logical_w;
    uint32_t logical_h;
    double   scale;
    uint32_t target_fps;
    void   (*on_before_tick)(void*);
    void*    tick_ctx;

    char     class_name_utf8[96];
    wchar_t  class_name_w[96];
    HINSTANCE hinst;
    HWND     hwnd;
    int      attached;
    int      has_frame;

    uint8_t* rgba_buf;
    uint8_t* bgra_buf;
    size_t   buf_cap;
    uint32_t buf_w;
    uint32_t buf_h;
};

static volatile LONG g_mud_win_class_seq = 0;

static uint32_t mud_win_mods(void) {
    uint32_t m = 0;
    if (GetKeyState(VK_SHIFT) & 0x8000)   m |= MUD_UI_MOD_SHIFT;
    if (GetKeyState(VK_CONTROL) & 0x8000) m |= MUD_UI_MOD_CTRL;
    if (GetKeyState(VK_MENU) & 0x8000)    m |= MUD_UI_MOD_ALT;
    if ((GetKeyState(VK_LWIN) & 0x8000) || (GetKeyState(VK_RWIN) & 0x8000)) m |= MUD_UI_MOD_META;
    return m;
}

static int32_t mud_win_translate_vk(WPARAM vk) {
    switch (vk) {
        case VK_RETURN: return MUD_UI_KEY_ENTER;
        case VK_ESCAPE: return MUD_UI_KEY_ESCAPE;
        case VK_BACK:   return MUD_UI_KEY_BACKSPACE;
        case VK_DELETE: return MUD_UI_KEY_DELETE;
        case VK_TAB:    return MUD_UI_KEY_TAB;
        case VK_SPACE:  return MUD_UI_KEY_SPACE;
        case VK_LEFT:   return MUD_UI_KEY_LEFT;
        case VK_RIGHT:  return MUD_UI_KEY_RIGHT;
        case VK_UP:     return MUD_UI_KEY_UP;
        case VK_DOWN:   return MUD_UI_KEY_DOWN;
        case VK_HOME:   return MUD_UI_KEY_HOME;
        case VK_END:    return MUD_UI_KEY_END;
        case VK_PRIOR:  return MUD_UI_KEY_PAGE_UP;
        case VK_NEXT:   return MUD_UI_KEY_PAGE_DOWN;
        default:
            if (vk >= 'A' && vk <= 'Z') return (int32_t)vk;
            if (vk >= '0' && vk <= '9') return (int32_t)vk;
            return MUD_UI_KEY_NONE;
    }
}

static double mud_win_dpi_scale(HWND hwnd) {
    typedef UINT (WINAPI *GetDpiForWindowFn)(HWND);
    HMODULE user32 = GetModuleHandleW(L"user32.dll");
    if (user32) {
        GetDpiForWindowFn fn = (GetDpiForWindowFn)(void*)GetProcAddress(user32, "GetDpiForWindow");
        if (fn && hwnd) {
            UINT dpi = fn(hwnd);
            if (dpi >= 48u) return (double)dpi / 96.0;
        }
    }
    return 1.0;
}

static void mud_win_rgba_to_bgra(const uint8_t* src, uint8_t* dst, size_t pixel_count) {
    for (size_t i = 0; i < pixel_count; ++i) {
        const size_t off = i * 4u;
        dst[off + 0u] = src[off + 2u];
        dst[off + 1u] = src[off + 1u];
        dst[off + 2u] = src[off + 0u];
        dst[off + 3u] = src[off + 3u];
    }
}

static void mud_win_send_mouse(MudPlatformView* st, int32_t kind, int32_t button, LPARAM lp, int32_t clicks, double wy) {
    if (!st || !st->ui_handle || !st->api.mouse_event) return;
    const double inv = st->scale > 0.0 ? (1.0 / st->scale) : 1.0;
    MudUiMouseEvent ev;
    memset(&ev, 0, sizeof(ev));
    ev.kind = kind;
    ev.button = button;
    ev.x = (double)GET_X_LPARAM(lp) * inv;
    ev.y = (double)GET_Y_LPARAM(lp) * inv;
    ev.wheel_dy = wy;
    ev.clicks = clicks;
    ev.mods = mud_win_mods();
    if (st->api.mouse_event(st->ui_handle, &ev)) {
        mud_platform_view_tick(st);
    }
}

static LRESULT CALLBACK mud_win_wndproc(HWND hwnd, UINT msg, WPARAM wp, LPARAM lp) {
    MudPlatformView* st = (MudPlatformView*)GetWindowLongPtrW(hwnd, GWLP_USERDATA);
    if (msg == WM_NCCREATE) {
        CREATESTRUCTW* cs = (CREATESTRUCTW*)lp;
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, (LONG_PTR)cs->lpCreateParams);
        return TRUE;
    }
    if (!st) return DefWindowProcW(hwnd, msg, wp, lp);

    switch (msg) {
        case WM_ERASEBKGND:
            return 1;
        case WM_PAINT: {
            PAINTSTRUCT ps;
            HDC hdc = BeginPaint(hwnd, &ps);
            if (st->has_frame && st->bgra_buf && st->buf_w > 0 && st->buf_h > 0) {
                RECT rc;
                GetClientRect(hwnd, &rc);
                BITMAPINFO bmi;
                memset(&bmi, 0, sizeof(bmi));
                bmi.bmiHeader.biSize = sizeof(BITMAPINFOHEADER);
                bmi.bmiHeader.biWidth = (LONG)st->buf_w;
                bmi.bmiHeader.biHeight = -(LONG)st->buf_h; /* top-down DIB */
                bmi.bmiHeader.biPlanes = 1;
                bmi.bmiHeader.biBitCount = 32;
                bmi.bmiHeader.biCompression = BI_RGB;
                StretchDIBits(
                    hdc,
                    0, 0, rc.right - rc.left, rc.bottom - rc.top,
                    0, 0, (int)st->buf_w, (int)st->buf_h,
                    st->bgra_buf, &bmi, DIB_RGB_COLORS, SRCCOPY
                );
            }
            EndPaint(hwnd, &ps);
            return 0;
        }
        case WM_SIZE: {
            const uint32_t pw = (uint32_t)LOWORD(lp);
            const uint32_t ph = (uint32_t)HIWORD(lp);
            const double inv = st->scale > 0.0 ? (1.0 / st->scale) : 1.0;
            const uint32_t lw = pw > 0 ? (uint32_t)llround((double)pw * inv) : 1u;
            const uint32_t lh = ph > 0 ? (uint32_t)llround((double)ph * inv) : 1u;
            if (lw != st->logical_w || lh != st->logical_h) {
                st->logical_w = lw;
                st->logical_h = lh;
                if (st->ui_handle && st->api.set_size) st->api.set_size(st->ui_handle, lw, lh);
                mud_platform_view_tick(st);
            }
            return 0;
        }
        case WM_TIMER:
            if (wp == MUD_WIN_TIMER_ID) mud_platform_view_tick(st);
            return 0;
        case WM_LBUTTONDOWN:
            SetFocus(hwnd);
            SetCapture(hwnd);
            mud_win_send_mouse(st, MUD_UI_MOUSE_DOWN, MUD_UI_BUTTON_LEFT, lp, 1, 0.0);
            return 0;
        case WM_LBUTTONDBLCLK:
            SetFocus(hwnd);
            mud_win_send_mouse(st, MUD_UI_MOUSE_DOWN, MUD_UI_BUTTON_LEFT, lp, 2, 0.0);
            return 0;
        case WM_LBUTTONUP:
            if (GetCapture() == hwnd) ReleaseCapture();
            mud_win_send_mouse(st, MUD_UI_MOUSE_UP, MUD_UI_BUTTON_LEFT, lp, 1, 0.0);
            return 0;
        case WM_RBUTTONDOWN:
            SetFocus(hwnd);
            mud_win_send_mouse(st, MUD_UI_MOUSE_DOWN, MUD_UI_BUTTON_RIGHT, lp, 1, 0.0);
            return 0;
        case WM_RBUTTONUP:
            mud_win_send_mouse(st, MUD_UI_MOUSE_UP, MUD_UI_BUTTON_RIGHT, lp, 1, 0.0);
            return 0;
        case WM_MOUSEMOVE:
            mud_win_send_mouse(st, MUD_UI_MOUSE_MOVE, MUD_UI_BUTTON_LEFT, lp, 1, 0.0);
            return 0;
        case WM_MOUSEWHEEL: {
            POINT pt = { GET_X_LPARAM(lp), GET_Y_LPARAM(lp) };
            ScreenToClient(hwnd, &pt);
            const double dy = (double)GET_WHEEL_DELTA_WPARAM(wp) / (double)WHEEL_DELTA;
            mud_win_send_mouse(st, MUD_UI_MOUSE_WHEEL, MUD_UI_BUTTON_LEFT, MAKELPARAM(pt.x, pt.y), 1, dy);
            return 0;
        }
        case WM_KEYDOWN: {
            if (!st->ui_handle || !st->api.key_event) break;
            MudUiKeyEvent ev;
            memset(&ev, 0, sizeof(ev));
            ev.kind = MUD_UI_KEY_EVENT_DOWN;
            ev.key_code = mud_win_translate_vk(wp);
            ev.mods = mud_win_mods();
            if (ev.key_code != MUD_UI_KEY_NONE && st->api.key_event(st->ui_handle, &ev)) {
                mud_platform_view_tick(st);
                return 0;
            }
            break;
        }
        case WM_CHAR: {
            if (!st->ui_handle || !st->api.key_event) break;
            if (wp >= 32 && wp < 127) {
                MudUiKeyEvent ev;
                memset(&ev, 0, sizeof(ev));
                ev.kind = MUD_UI_KEY_EVENT_TEXT;
                ev.key_code = (int32_t)wp;
                ev.mods = mud_win_mods();
                ev.text_utf8[0] = (uint8_t)wp;
                ev.text_len = 1u;
                if (st->api.key_event(st->ui_handle, &ev)) {
                    mud_platform_view_tick(st);
                    return 0;
                }
            }
            break;
        }
        default:
            break;
    }
    return DefWindowProcW(hwnd, msg, wp, lp);
}

static MudUiApi mud_win_resolve_api(const MudUiApi* user_api) {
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
    MudPlatformView* st = (MudPlatformView*)calloc(1, sizeof(MudPlatformView));
    if (!st) return NULL;
    st->ui_handle = cfg->ui_handle;
    st->api = mud_win_resolve_api(cfg->api);
    st->logical_w = cfg->initial_width ? cfg->initial_width : 640u;
    st->logical_h = cfg->initial_height ? cfg->initial_height : 336u;
    st->scale = cfg->initial_scale > 0.0 ? cfg->initial_scale : 1.0;
    st->target_fps = cfg->target_fps ? cfg->target_fps : 60u;
    st->on_before_tick = cfg->on_before_tick;
    st->tick_ctx = cfg->tick_ctx;
    st->hinst = GetModuleHandleW(NULL);

    char clean[41];
    size_t ci = 0;
    if (cfg->plugin_id) {
        for (const char* p = cfg->plugin_id; *p && ci < 40; ++p) {
            char c = *p;
            int ok = (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || (c >= '0' && c <= '9');
            clean[ci++] = ok ? c : '_';
        }
    }
    clean[ci] = '\0';
    if (ci == 0) strcpy(clean, "Plugin");

    LONG seq = InterlockedIncrement(&g_mud_win_class_seq);
    snprintf(st->class_name_utf8, sizeof(st->class_name_utf8), "MudWinView_%s_%ld", clean, (long)seq);
    MultiByteToWideChar(CP_UTF8, 0, st->class_name_utf8, -1, st->class_name_w, 96);

    WNDCLASSEXW wc;
    memset(&wc, 0, sizeof(wc));
    wc.cbSize = sizeof(wc);
    wc.style = CS_HREDRAW | CS_VREDRAW | CS_DBLCLKS;
    wc.lpfnWndProc = mud_win_wndproc;
    wc.hInstance = st->hinst;
    wc.hCursor = LoadCursorW(NULL, IDC_ARROW);
    wc.lpszClassName = st->class_name_w;
    if (!RegisterClassExW(&wc)) {
        free(st);
        return NULL;
    }
    return st;
}

void mud_platform_view_destroy(MudPlatformView* view) {
    if (!view) return;
    mud_platform_view_detach(view);
    UnregisterClassW(view->class_name_w, view->hinst);
    free(view->rgba_buf);
    free(view->bgra_buf);
    free(view);
}

int32_t mud_platform_view_attach(MudPlatformView* view, void* parent_handle) {
    if (!view || !parent_handle) return 0;
    mud_platform_view_detach(view);
    HWND parent = (HWND)parent_handle;
    view->scale = mud_win_dpi_scale(parent);
    if (view->ui_handle && view->api.set_scale) view->api.set_scale(view->ui_handle, view->scale);

    int pw = (int)llround((double)view->logical_w * view->scale);
    int ph = (int)llround((double)view->logical_h * view->scale);
    view->hwnd = CreateWindowExW(
        0, view->class_name_w, L"",
        WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS,
        0, 0, pw > 0 ? pw : 1, ph > 0 ? ph : 1,
        parent, NULL, view->hinst, view
    );
    if (!view->hwnd) return 0;
    view->attached = 1;
    UINT ms = view->target_fps > 0 ? (1000u / view->target_fps) : 16u;
    if (ms < 4u) ms = 4u;
    SetTimer(view->hwnd, MUD_WIN_TIMER_ID, ms, NULL);
    mud_platform_view_tick(view);
    return 1;
}

void mud_platform_view_detach(MudPlatformView* view) {
    if (!view) return;
    view->attached = 0;
    if (view->hwnd) {
        KillTimer(view->hwnd, MUD_WIN_TIMER_ID);
        DestroyWindow(view->hwnd);
        view->hwnd = NULL;
    }
}

void mud_platform_view_set_size(MudPlatformView* view, uint32_t width, uint32_t height) {
    if (!view || width == 0 || height == 0) return;
    view->logical_w = width;
    view->logical_h = height;
    if (view->ui_handle && view->api.set_size) view->api.set_size(view->ui_handle, width, height);
    if (view->hwnd) {
        int pw = (int)llround((double)width * view->scale);
        int ph = (int)llround((double)height * view->scale);
        SetWindowPos(view->hwnd, NULL, 0, 0, pw, ph, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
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
    if (view && view->hwnd) ShowWindow(view->hwnd, SW_SHOW);
}

void mud_platform_view_hide(MudPlatformView* view) {
    if (view && view->hwnd) ShowWindow(view->hwnd, SW_HIDE);
}

void mud_platform_view_tick(MudPlatformView* view) {
    if (!view || !view->ui_handle || !view->api.tick_and_render) return;
    if (view->on_before_tick) view->on_before_tick(view->tick_ctx);
    const uint32_t pw = (uint32_t)llround((double)view->logical_w * view->scale);
    const uint32_t ph = (uint32_t)llround((double)view->logical_h * view->scale);
    const uint32_t w = pw > 0 ? pw : 1u;
    const uint32_t h = ph > 0 ? ph : 1u;
    const size_t need = (size_t)w * (size_t)h * 4u;
    if (need > view->buf_cap) {
        uint8_t* r = (uint8_t*)realloc(view->rgba_buf, need);
        uint8_t* b = (uint8_t*)realloc(view->bgra_buf, need);
        if (!r || !b) {
            if (r) view->rgba_buf = r;
            if (b) view->bgra_buf = b;
            return;
        }
        view->rgba_buf = r;
        view->bgra_buf = b;
        view->buf_cap = need;
    }
    MudUiDirtyRect dirty;
    memset(&dirty, 0, sizeof(dirty));
    if (view->api.tick_and_render(view->ui_handle, view->rgba_buf, need, w, h, &dirty) && dirty.changed) {
        mud_win_rgba_to_bgra(view->rgba_buf, view->bgra_buf, (size_t)w * (size_t)h);
        view->buf_w = w;
        view->buf_h = h;
        view->has_frame = 1;
        if (view->hwnd) InvalidateRect(view->hwnd, NULL, FALSE);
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

int mud_platform_view_get_fd(const MudPlatformView* view) { (void)view; return -1; }
void* mud_platform_view_get_native_handle(const MudPlatformView* view) { return view ? (void*)view->hwnd : NULL; }
const char* mud_platform_view_get_class_name(const MudPlatformView* view) { return view ? view->class_name_utf8 : ""; }

#endif /* _WIN32 */
