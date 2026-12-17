#import <AppKit/AppKit.h>
#include <juce_audio_processors/juce_audio_processors.h>
#include <iostream>
#include <stdexcept>

namespace {
using namespace juce;

void check(bool condition, const char* what) {
    if (!condition) throw std::runtime_error(what);
}

struct Recorder : AudioProcessorParameter::Listener {
    int begins = 0, ends = 0;
    void parameterGestureChanged(int, bool start) override { start ? ++begins : ++ends; }
    void parameterValueChanged(int, float) override {}
};

void run() {
    ScopedJuceInitialiser_GUI init;
    std::unique_ptr<AudioProcessor> p(createPluginFilter());
    auto* gain = p->getParameters()[0];
    auto* mode = p->getParameters()[1];
    Recorder listener;
    gain->addListener(&listener);
    std::unique_ptr<AudioProcessorEditor> editor(p->createEditorAndMakeActive());
    check(editor && editor->getComponentID() == "mud-native", "missing native editor");
    NSView* surface = [[[NSView alloc] initWithFrame:NSMakeRect(0, 0, 800, 500)] autorelease];
    editor->addToDesktop(ComponentPeer::windowIsTemporary, surface);
    const auto child = [&](const char* id) -> juce::Component& {
        auto* c = editor->findChildWithID(id);
        check(c && c->getAccessibilityHandler(), "missing accessible target");
        return *c;
    };
    const auto pump = [] {
        [[NSRunLoop currentRunLoop] runUntilDate:[NSDate dateWithTimeIntervalSinceNow:0.02]];
    };
    const auto press = [&](const char* id, int key = KeyPress::returnKey) {
        auto& b = child(id);
        check(b.getAccessibilityHandler()->getRole() == AccessibilityRole::button, "action isn't a button");
        check(b.keyPressed(KeyPress(key)), "unhandled action");
        pump();
    };
    const auto expect = [&](float g, float m) {
        if (std::abs(gain->getValue() - g) > 1.e-5f || mode->getValue() != m)
            throw std::runtime_error("unexpected parameter values " + std::to_string(gain->getValue()) + ", "
                                     + std::to_string(mode->getValue()));
    };
    auto image = editor->createComponentSnapshot(editor->getLocalBounds());
    check(image.getPixelAt(0, 0) == Colour(0xff102030), "background");
    check(image.getPixelAt(40, 70) == Colour(0xff303030), "dial fill");
    editor->setSize(800, 500);
    check(child("gainDb").getBounds() == Rectangle<int>(40, 90, 200, 200), "resized dial hit region");
    check(child("saveA").getBounds() == Rectangle<int>(40, 330, 100, 80), "resized action hit region");
    press("saveA", KeyPress::spaceKey);
    child("gainDb").keyPressed(KeyPress(KeyPress::endKey));
    expect(1, 0);
    mode->setValueNotifyingHost(1.f);
    press("undo");
    expect(0.8f, 1); // Automation neither added a step nor got overwritten.
    press("redo");
    expect(1, 1);
    child("mode").keyPressed(KeyPress(KeyPress::leftKey));
    expect(1, 0.5f);
    auto* value = child("mode").getAccessibilityHandler()->getValueInterface();
    check(value && value->getCurrentValueAsString() == "Dense", "wrong choice");
    bool accessible = false;
    for (auto* component : editor->getChildren()) {
        auto* ax = component->getAccessibilityHandler();
        if (ax && ax->getRole() == AccessibilityRole::staticText && ax->getTitle() == "mode")
            accessible = ax->getValueInterface()->getCurrentValueAsString() == "Dense";
    }
    check(accessible, "bound value missing from accessibility tree");
    value->setValueAsString("Hot");
    expect(1, 1);
    press("saveB");
    press("recallA");
    expect(0.8f, 0);
    press("undo");
    expect(1, 1);
    MemoryBlock state;
    p->getStateInformation(state);
    p->editorBeingDeleted(editor.get());
    editor.reset();
    editor.reset(p->createEditorAndMakeActive());
    editor->addToDesktop(ComponentPeer::windowIsTemporary, surface);
    press("redo");
    expect(0.8f, 0);
    press("saveB");
    p->setStateInformation(state.getData(), int(state.getSize()));
    press("recallA");
    expect(0.8f, 0);
    press("recallB");
    expect(1, 1);
    child("gainDb").keyPressed(KeyPress(KeyPress::returnKey));
    auto& field = dynamic_cast<TextEditor&>(child("entry.gainDb"));
    check(field.getText() == "6", "numeric entry opened with wrong value");
    field.setText("12oops");
    field.keyPressed(KeyPress(KeyPress::returnKey));
    pump();
    expect(1, 1);
    field.setText("-7.75 dB");
    field.keyPressed(KeyPress(KeyPress::returnKey));
    pump();
    expect(16.25f / 30, 1);
    child("gainDb").keyPressed(KeyPress(KeyPress::returnKey));
    check(field.getText() == "-7.75", "round-trip numeric precision");
    field.setText("-12");
    field.keyPressed(KeyPress(KeyPress::escapeKey));
    pump();
    expect(16.25f / 30, 1);
    press("undo");
    expect(1, 1);
    auto& dial = child("gainDb");
    const auto event = [&](float y, int modifiers, int clicks = 1) {
        return MouseEvent(Desktop::getInstance().getMainMouseSource(), {5, y}, ModifierKeys(modifiers),
                          0, 0, 0, 0, 0, &dial, &dial, Time(), {5, 0}, Time(), clicks, y != 0);
    };
    dial.mouseDown(event(0, ModifierKeys::leftButtonModifier));
    dial.mouseDrag(event(90, ModifierKeys::leftButtonModifier));
    dial.mouseDrag(event(180, ModifierKeys::leftButtonModifier | ModifierKeys::shiftModifier));
    dial.mouseUp(event(180, 0));
    expect(0.45f, 1);
    press("undo");
    expect(1, 1);
    dial.mouseDown(event(0, ModifierKeys::leftButtonModifier, 2));
    expect(0.8f, 1);
    dial.mouseDown(event(0, ModifierKeys::rightButtonModifier));
    check(field.isVisible() && field.getText() == "0", "right-click entry");
    check(listener.begins == 13 && listener.ends == listener.begins, "unbalanced or missing host gestures");
    p->editorBeingDeleted(editor.get());
    gain->removeListener(&listener);
}
}

int main() {
    @autoreleasepool {
        [NSApplication sharedApplication];
        [NSApp setActivationPolicy:NSApplicationActivationPolicyProhibited];
        run();
        std::cout << "native actions, resize, gestures and host state passed\n";
    }
}
