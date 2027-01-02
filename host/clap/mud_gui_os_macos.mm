// Thin macOS OS helpers for PresetChromeBar clipboard copy/paste & Finder reveal (ZERO JUCE).

#import <AppKit/AppKit.h>
#include <stddef.h>
#include <stdint.h>
#include <string.h>

extern "C" {

void mud_os_clipboard_set_utf8(const char* utf8, size_t len) {
    if (!utf8 || len == 0) return;
    @autoreleasepool {
        NSString* str = [[[NSString alloc] initWithBytes:utf8 length:len encoding:NSUTF8StringEncoding] autorelease];
        if (!str) return;
        NSPasteboard* pb = [NSPasteboard generalPasteboard];
        [pb clearContents];
        [pb setString:str forType:NSPasteboardTypeString];
    }
}

size_t mud_os_clipboard_get_utf8(char* out_buf, size_t out_cap) {
    if (!out_buf || out_cap == 0) return 0;
    out_buf[0] = '\0';
    @autoreleasepool {
        NSPasteboard* pb = [NSPasteboard generalPasteboard];
        NSString* str = [pb stringForType:NSPasteboardTypeString];
        if (!str) return 0;
        const char* utf8 = [str UTF8String];
        if (!utf8) return 0;
        size_t n = strlen(utf8);
        if (n >= out_cap) n = out_cap - 1;
        memcpy(out_buf, utf8, n);
        out_buf[n] = '\0';
        return n;
    }
}

void mud_os_reveal_directory(const char* path_utf8) {
    if (!path_utf8 || !path_utf8[0]) return;
    @autoreleasepool {
        NSString* path = [NSString stringWithUTF8String:path_utf8];
        if (!path) return;
        NSURL* url = [NSURL fileURLWithPath:path isDirectory:YES];
        [[NSWorkspace sharedWorkspace] openURL:url];
    }
}

} // extern "C"
