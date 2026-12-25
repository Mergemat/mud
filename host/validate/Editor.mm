// Exercise the packaged editor through macOS accessibility.
// The host never needs the generated source, a desktop event or an audio device.
#include "Probe.h"
#import <AppKit/AppKit.h>
#import <objc/runtime.h>
#include "../NativeRehearsal.hpp"

// Offline host shell. Never ordered onto a screen, never key, never active.
// Only the embedded drawing surface needs to see a visible window.
@interface MUDProbePanel : NSWindow
@end
@implementation MUDProbePanel
- (BOOL)isVisible { return YES; }
- (BOOL)canBecomeKeyWindow { return NO; }
- (BOOL)canBecomeMainWindow { return NO; }
- (NSWindowOcclusionState)occlusionState { return NSWindowOcclusionStateVisible; }
@end

namespace mud::probe {
template<typename Test>
void until(Test done, const String& what, double seconds = 3.0) {
    const auto started = Clock::now();
    while (!done()) {
        if (elapsed(started) > seconds * 1000.0) throw std::runtime_error(what.toStdString());
        @autoreleasepool {
            [[NSRunLoop currentRunLoop] runUntilDate:[NSDate dateWithTimeIntervalSinceNow:0.005]];
        }
    }
}

String json(const var& v) { return JSON::toString(v, true, 17); }

struct HostedEditor {
    HostedEditor(AudioPluginInstance& owner, int width, int height) : instance(owner) {
        require(instance.hasEditor(), "The packaged product has no editor");
        editor.reset(instance.createEditorAndMakeActive());
        require(editor != nullptr, "The packaged editor could not be created");
        panel = [[[MUDProbePanel alloc] initWithContentRect:NSMakeRect(0, 0, width, height)
            styleMask:NSWindowStyleMaskBorderless backing:NSBackingStoreBuffered defer:NO] autorelease];
        [panel setReleasedWhenClosed:NO];
        editor->addToDesktop(ComponentPeer::windowIsTemporary | ComponentPeer::windowIgnoresKeyPresses
                             | ComponentPeer::windowIgnoresMouseClicks, panel.contentView);
        editor->setVisible(true);
    }
    ~HostedEditor() {
        editor->setVisible(false);
        instance.editorBeingDeleted(editor.get());
        editor.reset();
    }
    AudioPluginInstance& instance;
    std::unique_ptr<AudioProcessorEditor> editor;
    MUDProbePanel* panel = nil;
};

// JUCE embeds the plugin's own accessibility tree below the format wrapper.
// Walk the in-process AppKit objects, without desktop access or synthetic input.
struct NativeInspector : HostedEditor {
    NativeInspector(AudioPluginInstance& owner, const var& job)
        : HostedEditor(owner, job["scene"]["width"], job["scene"]["height"]) {
        const auto& scene = job["scene"];
        const auto* nodes = scene["nodes"].getArray();
        require(nodes && int(scene["width"]) > 0 && int(scene["height"]) > 0, "Invalid native scene");
        StringArray expected, toggles;
        int expectedButtons = 0;
        for (const auto& node : *nodes) {
            const auto type = node["type"].toString();
            if (type == "Drag" || type == "Knob" || type == "Slider" || type == "Select")
                expected.add(node["bind"].toString());
            if (type == "Toggle") toggles.add(node["bind"].toString());
            if (type == "Button" || type == "Action") ++expectedButtons;
            if (type == "XYPad") {
                expected.add(node["bindX"].toString());
                expected.add(node["bindY"].toString());
            }
        }

        id group = nil;
        until([&] {
            group = findGroup(panel.contentView, job["name"].toString());
            return editor->getWidth() == int(scene["width"]) && editor->getHeight() == int(scene["height"])
                && group != nil;
        }, "Missing packaged native editor or incorrect scene dimensions");
        require(!panel.keyWindow && !panel.mainWindow, "Unexpected interactive editor window");
        collect(group);
        const auto* params = job["params"].getArray();
        for (id slider : sliders) {
            const auto key = String::fromUTF8([[slider accessibilityLabel] UTF8String]);
            const int index = expected.indexOf(key);
            require(index >= 0, "Unexpected native control " + key);
            expected.remove(index);
            require([slider isAccessibilityEnabled] && !NSIsEmptyRect([slider accessibilityFrame])
                    && [slider isAccessibilitySelectorAllowed:@selector(setAccessibilityValue:)],
                    "Inaccessible native control " + key);
            const auto param = std::find_if(params->begin(), params->end(), [&](const var& p) {
                return p["id"].toString() == key;
            });
            require(param != params->end(), "Unknown native parameter " + key);
            const auto title = param->getProperty("label", key).toString();
            // JUCE suppresses a title identical to the spoken value.
            const auto actual = String::fromUTF8([[slider accessibilityTitle] UTF8String]);
            const auto spoken = String::fromUTF8([[slider accessibilityValue] UTF8String]);
            require(actual == title || (actual.isEmpty() && title == spoken),
                    "Incorrect native control title for " + key);
            if (param == params->begin() && !first) first = slider;
        }
        require(expected.isEmpty(), "Missing native controls: " + expected.joinIntoString(", "));
        for (id button : buttons) {
            const auto label = [button accessibilityLabel];
            require([button isAccessibilityEnabled] && !NSIsEmptyRect([button accessibilityFrame]) &&
                    [button isAccessibilitySelectorAllowed:@selector(accessibilityPerformPress)] &&
                    ([label length] || [[button accessibilityTitle] length]), "Inaccessible native button");
            if ([[button accessibilityRole] isEqual:NSAccessibilityCheckBoxRole]) {
                const auto key = String::fromUTF8([label UTF8String]);
                const int index = toggles.indexOf(key);
                require(index >= 0, "Unexpected native switch " + key);
                toggles.remove(index);
                if (!first && !params->isEmpty() && (*params)[0]["id"].toString() == key) {
                    first = button;
                    firstToggle = true;
                }
            } else --expectedButtons;
        }
        require(toggles.isEmpty() && !expectedButtons, "Native button count does not match the scene");
    }
    static id findGroup(id root, const String& name) {
        if ([[root accessibilityRole] isEqual:NSAccessibilityGroupRole]
            && name == String::fromUTF8([[root accessibilityTitle] UTF8String])) return root;
        for (id child in [root accessibilityChildren])
            if (id group = findGroup(child, name)) return group;
        return nil;
    }
    void collect(id root) {
        if ([[root accessibilityRole] isEqual:NSAccessibilitySliderRole]
            || [[root accessibilityRole] isEqual:NSAccessibilityPopUpButtonRole]) sliders.push_back(root);
        if ([[root accessibilityRole] isEqual:NSAccessibilityButtonRole]
            || [[root accessibilityRole] isEqual:NSAccessibilityCheckBoxRole]) buttons.push_back(root);
        for (id child in [root accessibilityChildren]) collect(child);
    }
    static String valueText(const var& control, double target) {
        if (auto* choices = control["choices"].getArray())
            for (const auto& choice : *choices)
                if (float(choice["value"]) == float(target)) return choice["label"].toString();
        return json(target);
    }
    void waitValue(const var& control, double target) {
        if (!first) return;
        const auto expected = valueText(control, target);
        const double range = double(control["max"]) - double(control["min"]);
        until([&] {
            if (firstToggle) {
                id state = [first accessibilityValue];
                const bool on = target >= double(control["min"]) + range / 2;
                return [state isKindOfClass:[NSNumber class]] && bool([state boolValue]) == on;
            }
            NSString* value = [first accessibilityValue];
            if (![value isKindOfClass:[NSString class]]) return false;
            if (control["choices"].isArray()) return expected == String::fromUTF8(value.UTF8String);
            double number = 0;
            return [[NSScanner scannerWithString:value] scanDouble:&number]
                && std::abs(number - target) < range * 3e-5;
        }, "Native control " + control["id"].toString() + " did not display " + expected);
    }
    void edit(const var& control, double target) {
        if (firstToggle) {
            require([first accessibilityPerformPress], "Native toggle activation failed");
            return;
        }
        [first setAccessibilityValue:[NSString stringWithUTF8String:valueText(control, target).toRawUTF8()]];
    }
    void capture(const String& path) {
        // Pump in short turns so both the analysis worker and the 34 ms
        // repaint timer run before AppKit snapshots the embedded peer.
        const auto started = Clock::now();
        until([&] { return elapsed(started) >= 100; }, "Native capture timed out");
        NSView* surface = static_cast<NSView*>(editor->getWindowHandle());
        NSBitmapImageRep* bitmap = [surface bitmapImageRepForCachingDisplayInRect:surface.bounds];
        require(bitmap != nil, "Could not allocate native editor capture");
        [surface cacheDisplayInRect:surface.bounds toBitmapImageRep:bitmap];
        NSData* png = [bitmap representationUsingType:NSBitmapImageFileTypePNG properties:@{}];
        require([png writeToFile:[NSString stringWithUTF8String:path.toRawUTF8()] atomically:YES],
                "Could not save native editor capture to " + path);
    }
    std::vector<id> sliders, buttons;
    bool firstToggle = false;
    id first = nil;
};

#include "Rehearsal.hpp"

void attachSample(AudioPluginInstance& effect,const var& job) {
    setenv("MUD_PRIVATE_REHEARSAL","1",1);
    OffscreenScene scene(effect,job);
    setenv("MUD_PRIVATE_REHEARSAL","0",1);
    auto load=scene.command("drop");
    load.getDynamicObject()->setProperty("path",job["sample_file"]);
    scene.call(load);
    until([&]{return scene.state("inspect")["sample"].toString()==job["sample_file"].toString();},
          "Dropped sample did not load");
}

struct Gestures final : AudioProcessorParameter::Listener {
    explicit Gestures(AudioProcessorParameter* p) : param(p) { if (param) param->addListener(this); }
    ~Gestures() override { if (param) param->removeListener(this); }
    void parameterValueChanged(int, float v) override { value = v; ++changes; }
    void parameterGestureChanged(int, bool start) override { start ? ++started : ++ended; }
    AudioProcessorParameter* param = nullptr;
    std::atomic<int> changes{0}, started{0}, ended{0};
    std::atomic<float> value{-1};
};

void inspectEditor(AudioPluginInstance& effect, AudioProcessorParameter* param,
                    const var& job, const Buffer& dry, DynamicObject& result) {
    const auto started = Clock::now();
    var editorReport(new DynamicObject());
    auto& report = *editorReport.getDynamicObject();
    auto reference = readWav(job["editor_reference"].toString());
    const int latency = job["latency_samples"];
    const bool has = param != nullptr;
    const auto control = has ? job["params"][0] : var();
    const auto id = control["id"].toString();
    const double lo = control["min"], hi = control["max"];
    const bool toHigh = has && static_cast<float>(control["default"]) < (lo + hi) / 2;
    const float hostTarget = toHigh ? 1.f : 0.f, editTarget = 1.f - hostTarget;
    const double hostValue = toHigh ? hi : lo, editValue = toHigh ? lo : hi;
    MemoryBlock saved;
    @autoreleasepool {
        NativeInspector ui(effect, job);
        const bool interactive = ui.first != nil;
        {
            report.setProperty("kind", "native");
            report.setProperty("controls", int(ui.sliders.size() + ui.buttons.size()));
            if (!interactive)
                report.setProperty("gesture_skipped", has ? "First parameter has no slider, switch or choice region" : "No parameters");
            if (interactive) ui.waitValue(control, control["default"]);
        }
        report.setProperty("open_ms", elapsed(started));
        report.setProperty("parameter", has ? var(id) : var{});
        Buffer actual(dry);
        renderRange(effect, actual, 0, 8192);
        if (has) {
            param->beginChangeGesture();
            param->setValueNotifyingHost(hostTarget);
            param->endChangeGesture();
        }
        renderRange(effect, actual, 8192, 16384);
        {
            if (has) {
                ui.waitValue(control, hostValue);
                effect.getStateInformation(saved);
                require(saved.getSize() > 0, "Missing native editor state");
            }
        }
        report.setProperty("host_to_editor", interactive ? var(true) : var{});
        if (interactive) {
            Gestures observer(param);
            ui.edit(control, editValue);
            until([&] {
                return observer.started == 1 && observer.ended == 1 && observer.changes > 0 &&
                       std::abs(observer.value.load() - editTarget) < 2e-5f &&
                       std::abs(param->getValue() - editTarget) < 2e-5f;
            }, "Public editor edit did not complete a host gesture");
            report.setProperty("began", observer.started.load());
            report.setProperty("ended", observer.ended.load());
            report.setProperty("changes", observer.changes.load());
        } else if (has) {
            // Preserve the reference schedule for display-only scenes.
            param->beginChangeGesture();
            param->setValueNotifyingHost(editTarget);
            param->endChangeGesture();
        }
        report.setProperty("editor_to_host", interactive ? var(true) : var{});
        renderRange(effect, actual, 16384, frames);
        Error automation(actual, reference, false);
        report.setProperty("automation_max_abs", automation.peak);
        report.setProperty("automation_rms", automation.rms);
        {
            if (has) {
                require(std::abs(param->getValue() - editTarget) < 2e-5f, "Second automation target failed");
                ui.waitValue(control, editValue);
            }
        }
        checkBypass(effect, true, true);
        Buffer bypass(dry);
        renderRange(effect, bypass, 0, 16384);
        checkBypass(effect, true, false);
        for (int ch = 0; ch < 2; ++ch)
            for (int i = 0; i < 16384; ++i)
                require(bypass.getSample(ch, i) == dry.getSample(ch, (frames + i - latency) % frames),
                        "Warm bypass differs from latency-aligned input");
        checkBypass(effect, false, true);
        report.setProperty("bypass", true);
        {
            if (has) {
                effect.setStateInformation(saved.getData(), static_cast<int>(saved.getSize()));
                until([&] { return std::abs(param->getValue() - hostTarget) < 2e-5f; },
                      "Native parameter state was not restored");
                ui.waitValue(control, hostValue);
                report.setProperty("state", true);
            }
        }
    }
    @autoreleasepool {
        NativeInspector reopened(effect, job);
        {
            if (has) reopened.waitValue(control, hostValue);
            if (job.hasProperty("capture")) {
                // Keep screenshot material separate from the deterministic
                // host/gesture comparisons. Fill six seconds of history.
                if (has) param->setValueNotifyingHost(param->getDefaultValue());
                effect.reset();
                constexpr int length = 6 * rate + rate / 4;
                auto preview = readWav(job["capture_input"].toString(), length);
                const auto start = Clock::now();
                for (int offset=0; offset<length; offset+=8192) {
                    renderRange(effect, preview, offset, std::min(length,offset+8192));
                    const double target = 24.0 * (offset / 8192 + 1);
                    until([&] { return elapsed(start) >= target; }, "Capture did not advance");
                }
                reopened.capture(job["capture"].toString());
                report.setProperty("capture_frames", length);
            }
        }
    }
    report.setProperty("reopened", true);
    report.setProperty("elapsed_ms", elapsed(started));
    report.setProperty("ok", true);
    result.setProperty("editor", editorReport);
}

} // namespace mud::probe

int main() {
    @autoreleasepool {
        [[NSApplication sharedApplication] setActivationPolicy:NSApplicationActivationPolicyProhibited];
        return mud::probe::run();
    }
}
