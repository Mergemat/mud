// Programmatic macOS Standalone entry point for CommandLineTools-only builds
// (no Xcode `ibtool` / `.nib` required). Uses clap-wrapper's CoreAudio/CoreMIDI
// standalone host and `ClapWrapperAppDelegate` directly.

#import <Cocoa/Cocoa.h>
#include "detail/standalone/entry.h"
#import "detail/standalone/macos/AppDelegate.h"

int main(int argc, const char* argv[]) {
    if (freeaudio::clap_wrapper::standalone::mainListAudioDevices(argc, argv)) return 0;

    @autoreleasepool {
        NSApplication* app = [NSApplication sharedApplication];
        [app setActivationPolicy:NSApplicationActivationPolicyRegular];

        ClapWrapperAppDelegate* delegate = [[ClapWrapperAppDelegate alloc] init];
        NSWindow* win = [[NSWindow alloc]
            initWithContentRect:NSMakeRect(200, 200, 640, 360)
                      styleMask:(NSWindowStyleMaskTitled | NSWindowStyleMaskClosable |
                                 NSWindowStyleMaskMiniaturizable | NSWindowStyleMaskResizable)
                        backing:NSBackingStoreBuffered
                          defer:NO];
        [delegate setWindow:win];
        [app setDelegate:delegate];

        NSMenu* menubar = [[NSMenu alloc] init];
        NSMenuItem* appMenuItem = [[NSMenuItem alloc] init];
        [menubar addItem:appMenuItem];
        [app setMainMenu:menubar];

        NSMenu* appMenu = [[NSMenu alloc] init];
        [appMenu addItemWithTitle:@"Audio Settings..."
                           action:@selector(openAudioSettingsWindow:)
                    keyEquivalent:@","];
        [appMenu addItem:[NSMenuItem separatorItem]];
        [appMenu addItemWithTitle:@"Quit"
                           action:@selector(terminate:)
                    keyEquivalent:@"q"];
        [appMenuItem setSubmenu:appMenu];

        [app run];
    }
    return 0;
}
