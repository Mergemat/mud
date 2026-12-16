// WebKit gets a drawable parent. Never order it, activate the application,
// send input or let the embedded page play media.
@interface WaveTimingPanel : NSWindow
@end
@implementation WaveTimingPanel
- (BOOL)isVisible { return YES; }
- (BOOL)canBecomeKeyWindow { return NO; }
- (BOOL)canBecomeMainWindow { return NO; }
- (NSWindowOcclusionState)occlusionState { return NSWindowOcclusionStateVisible; }
@end

namespace wave::probe {
static void pump() {
    @autoreleasepool {
        [[NSRunLoop currentRunLoop] runUntilDate:[NSDate dateWithTimeIntervalSinceNow:0.002]];
    }
}

template<class Predicate>
static void waitFor(Predicate ready) {
    const auto began = Clock::now();
    while (!ready()) {
        require(elapsed(began) < 8000, "Timed out waiting for packaged WebKit editor");
        pump();
    }
}

class View {
public:
    View(AudioPluginInstance& plugin, bool capture)
        : owner(plugin), editor(plugin.createEditorAndMakeActive()) {
        require(editor != nullptr, "No packaged editor");
        panel = [[[WaveTimingPanel alloc] initWithContentRect:NSMakeRect(0,0,900,560)
            styleMask:NSWindowStyleMaskBorderless backing:NSBackingStoreBuffered defer:NO] autorelease];
        [panel setReleasedWhenClosed:NO];
        editor->addToDesktop(ComponentPeer::windowIsTemporary | ComponentPeer::windowIgnoresKeyPresses
                             | ComponentPeer::windowIgnoresMouseClicks, panel.contentView);
        editor->setVisible(true);
        waitFor([&] { browser = find(panel.contentView); return browser != nil; });
        __block bool suspended = false;
        [browser setAllMediaPlaybackSuspended:YES completionHandler:^{ suspended = true; }];
        waitFor(^bool { return suspended; });
        waitFor([&] {
            return !browser.loading && eval("document.readyState==='complete' && window.Wave?.native") == "1";
        });
        require(!panel.keyWindow && !panel.mainWindow, "Interactive editor window");
        // Read demand once, without adding a full-rate subscriber in stock mode.
        eval(R"JS((() => {
            const q = window.waveTiming = {states:0, audio:[], spectra:0};
            q.off = Wave.subscribe(s => { q.states++; q.scope = s.scope.length; });
            return true;
        })())JS");
        waitFor([&] { return eval("waveTiming.scope === 256") == "1"; });
        stock = eval("window[Symbol.for('wave.host')].spectrumActive") == "1";
        if (capture) eval(R"JS((() => {
            const q = waveTiming;
            q.unlisten = Wave.onAudio(a => { if (!a.stopped) q.audio.push(a); });
            q.unspectrum = Wave.onSpectrum(s => { if (!s.stopped) q.spectra++; });
            return true;
        })())JS");
        const auto start = Clock::now();
        waitFor([&] { return elapsed(start) >= 110; });
        eval("waveTiming.states = 0");
    }

    ~View() {
        editor->setVisible(false);
        owner.editorBeingDeleted(editor.get());
    }

    String eval(const String& code) {
        __block String result, error;
        __block bool done = false;
        [browser evaluateJavaScript:[NSString stringWithUTF8String:code.toRawUTF8()]
          completionHandler:^(id value, NSError* e) {
            if (e) error = String::fromUTF8(e.localizedDescription.UTF8String);
            else if (value) result = String::fromUTF8([[value description] UTF8String]);
            done = true;
        }];
        waitFor(^bool { return done; });
        require(error.isEmpty(), "WebKit: " + error);
        return result;
    }

    void show(bool visible) { editor->setVisible(visible); }
    void reload() {
        [browser reload];
        waitFor([&] {
            return !browser.loading && eval("!!window.Wave?.native && !window.waveTiming") == "1";
        });
    }

    bool stock = false;

private:
    static WKWebView* find(NSView* node) {
        if ([node isKindOfClass:[WKWebView class]]) return static_cast<WKWebView*>(node);
        for (NSView* child in node.subviews) if (auto* view = find(child)) return view;
        return nil;
    }

    AudioPluginInstance& owner;
    std::unique_ptr<AudioProcessorEditor> editor;
    WaveTimingPanel* panel = nil;
    WKWebView* browser = nil;
};
} // namespace wave::probe
