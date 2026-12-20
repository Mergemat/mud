#pragma once

#if JUCE_MAC
// Private, in-process interface. Never exchange JUCE objects across the two
// separately linked copies of JUCE. The receiver copies bytes during the call.
namespace mud {
struct RehearsalPeer {
    using Reply = void (*)(void*, const void*, size_t);
    void* context;
    bool (*dispatch)(void*, const char*, void*, Reply);
    static const void* key() { return reinterpret_cast<const void*>(sel_registerName("mudRehearsalPeerV1")); }
};
}

#if defined(MUD_NATIVE_VIEW)
namespace mud::host {
class NativeRehearsal final {
    int metalDraws = 0;
public:
    static bool requested() {
        return SystemStats::getEnvironmentVariable("MUD_PRIVATE_REHEARSAL", "") == "1";
    }

    template <class Scene>
    void attach(Scene& scene) {
        const RehearsalPeer peer { &scene, [](void* context, const char* json, void* user,
                                             RehearsalPeer::Reply reply) -> bool {
            auto& editor = *static_cast<Scene*>(context);
            try {
                const auto event = JSON::parse(String::fromUTF8(json));
                const auto type = event["type"].toString();
#ifdef MUD_HAS_SAMPLE
                if (type == "drop") {
                    editor.filesDropped({event["path"].toString()},0,0);
                    return true;
                }
#endif
                if (type == "capture") {
                    for (auto& layer : editor.layers) {
                        if (layer.type != "Shader") continue;
#if defined(MUD_SHADER) && !defined(MUD_VULKAN)
                        const auto size = layer.bounds.transformedBy(editor.transform);
                        if (!layer.shader || !layer.shader->tick(size.getWidth(), size.getHeight(),
                                editor.source.controls, *editor.currentFrame(), editor.rehearsalTime, editor.uniforms))
                            return false;
                        ++editor.rehearsal.metalDraws;
#else
                        return false;
#endif
                    }
                    MemoryOutputStream image;
                    auto bitmap = editor.createComponentSnapshot(editor.getLocalBounds());
                    if (!PNGImageFormat().writeImageToStream(bitmap, image)) return false;
                    reply(user, image.getData(), image.getDataSize());
                    return true;
                }
                if (type == "resize") {
                    editor.setSize(event["width"], event["height"]);
                    return editor.getWidth() == int(event["width"]) && editor.getHeight() == int(event["height"]);
                }
                if (type == "inspect") {
                    var report(new DynamicObject());
#ifdef MUD_HAS_SAMPLE
                    report.getDynamicObject()->setProperty("sample",editor.source.samples.reference());
#endif
                    Array<var> controls, text;
                    for (auto* control : editor.getChildren()) {
                        const auto id = control->getComponentID();
                        bool interactive = false, children = false;
                        control->getInterceptsMouseClicks(interactive, children);
                        if (!interactive || !control->isVisible()) continue;
                        var item(new DynamicObject());
                        auto* fields = item.getDynamicObject();
                        fields->setProperty("target", id);
                        fields->setProperty("x", control->getX());
                        fields->setProperty("y", control->getY());
                        fields->setProperty("width", control->getWidth());
                        fields->setProperty("height", control->getHeight());
                        controls.add(std::move(item));
                    }
                    for (const auto& node : editor.layers)
                        if (node.type == "Readout" || node.type == "Value" || node.type == "Text")
                            text.add(node.label(editor.source, editor.currentFrame()));
                    report.getDynamicObject()->setProperty("metal_draws", editor.rehearsal.metalDraws);
                    report.getDynamicObject()->setProperty("controls", std::move(controls));
                    report.getDynamicObject()->setProperty("labels", std::move(text));
                    const auto result = JSON::toString(report, true, 17);
                    reply(user, result.toRawUTF8(), result.getNumBytesAsUTF8());
                    return true;
                }
                if (type == "state") {
                    var state(new DynamicObject());
                    for (size_t i = 0; i < parameterCount; ++i)
                        state.getDynamicObject()->setProperty(parameters[i].id, editor.source.read(i));
                    const auto text = JSON::toString(state, true, 17);
                    reply(user, text.toRawUTF8(), text.getNumBytesAsUTF8());
                    return true;
                }
                if (type == "tick") {
                    const double now = event["at"];
                    editor.rehearsalDelta = now - editor.rehearsalTime;
                    editor.rehearsalTime = now;
                    editor.advanceScene(!bool(event["refresh"]));
                    return true;
                }
                if (type == "set") {
                    const int i = event["index"];
                    if (i < 0 || size_t(i) >= parameterCount) return false;
                    auto& param = *editor.source.controls[i];
                    param.beginChangeGesture();
                    editor.source.set(size_t(i), event["value"]);
                    param.endChangeGesture();
                    return true;
                }
                return editor.rehearsal.input(editor, event, editor.rehearsalTime);
            } catch (...) { return false; }
        }};
        auto data = CFDataCreate(nullptr, reinterpret_cast<const UInt8*>(&peer), sizeof(peer));
        objc_setAssociatedObject(static_cast<id>(scene.getWindowHandle()), RehearsalPeer::key(),
                                 reinterpret_cast<id>(const_cast<void*>(static_cast<const void*>(data))),
                                 OBJC_ASSOCIATION_RETAIN_NONATOMIC);
        CFRelease(data);
    }

    void detach(juce::Component& component) {
        if (auto* handle = component.getWindowHandle())
            objc_setAssociatedObject(static_cast<id>(handle), RehearsalPeer::key(), nil, OBJC_ASSOCIATION_ASSIGN);
    }

private:
    // Route pointer capture inside this one component tree. No desktop or
    // system event is posted, no screen coordinates or global focus required.
    bool input(juce::Component& root, const var& e, double seconds) {
        const auto type = e["type"].toString();
        const auto target = e["target"].toString();
        juce::Component* control = nullptr;
        juce::Point<float> point { float(e["x"]), float(e["y"]) };
        if (target.isNotEmpty()) {
            control = root.findChildWithID(target);
            if (!control || !control->isVisible()) return false;
            point = control->getBounds().toFloat().getCentre();
        }
        const int mods = (e["shift"] ? ModifierKeys::shiftModifier : 0)
                       | (e["alt"] ? ModifierKeys::altModifier : 0);
        if (type == "key") {
            if (!control && e.hasProperty("x")) {
                control = root.getComponentAt(point.roundToInt());
                if (!control) return false;
            }
            if (!control) control = focus ? focus.getComponent() : &root;
            const auto name = e["key"].toString();
            auto key = KeyPress::createFromDescription(name);
            if (!key.isValid()) return false;
            return control->keyPressed(KeyPress(key.getKeyCode(), key.getModifiers().withFlags(mods),
                                                name.length() == 1 ? name[0] : 0));
        }
        if (held && (type == "move" || type == "up")) {
            control = held;
            if (e.hasProperty("dx")) point = origin.translated(float(e["dx"]), float(e["dy"]));
        }
        if (!control) control = root.getComponentAt(point.roundToInt());
        if (!control) return false;
        const auto time = Time(1000000 + int64(seconds * 1000.0));
        if (type == "down") {
            if (held) return false;
            focus = held = control;
            origin = point;
            began = time;
            button = e["right"] ? ModifierKeys::rightButtonModifier : ModifierKeys::leftButtonModifier;
            clicks = int(e.getProperty("clicks", 1));
        }
        MouseEvent event(Desktop::getInstance().getMainMouseSource(), control->getLocalPoint(&root, point),
            ModifierKeys(mods | (held && type != "up" ? button : 0)), 0, 0, 0, 0, 0,
            control, control, time, control->getLocalPoint(&root, origin), began, clicks, point != origin);
        if (type == "down") control->mouseDown(event);
        else if (type == "move") {
            if (held) control->mouseDrag(event);
            else control->mouseMove(event);
        } else if (type == "up" && held) {
            control->mouseUp(event);
            if (clicks == 2 && held) held->mouseDoubleClick(event);
            held = nullptr;
        } else if (type == "scroll") {
            MouseWheelDetails wheel {};
            wheel.deltaX = e["dx"];
            wheel.deltaY = e["dy"];
            control->mouseWheelMove(event, wheel);
        } else return false;
        return true;
    }
    juce::Component::SafePointer<juce::Component> focus, held;
    juce::Point<float> origin;
    Time began;
    int clicks = 1, button = 0;
};
} // namespace mud::host
#endif

#elif defined(MUD_NATIVE_VIEW)
namespace mud::host {
struct NativeRehearsal {
    static constexpr bool requested() { return false; }
    void attach(juce::Component&) {}
    void detach(juce::Component&) {}
};
} // namespace mud::host
#endif
