#pragma once
#include "MUDScene.h"
#include "NativeActions.hpp"
#include "NativeAssets.hpp"
namespace mud::host {
static Colour sceneColour(const var& value, Colour fallback = Colours::transparentBlack) {
    if (!value.isString()) return fallback;
    auto hex = value.toString().substring(1);
    if (hex.length() == 3 || hex.length() == 4) {
        String expanded;
        for (auto c : hex) expanded << c << c;
        hex = expanded;
    }
    const auto n = static_cast<uint32>(hex.getHexValue64());
    return Colour(hex.length() == 8 ? ((n >> 8) | (n << 24)) : n | 0xff000000u);
}

}

// Keep the endpoints and both extrema in input order for each column.
// Narrow peaks survive even when hundreds of samples share the same pixel.
namespace mud::host {
template<class PointAt>
static void plotEnvelope(Path& path, int count, PointAt pointAt) {
    auto start=pointAt(0);
    path.startNewSubPath(start);
    int first=0;
    while (first<count) {
        const auto column=std::floor(pointAt(first).x);
        int low=first, high=first, next=first+1;
        for (;next<count && std::floor(pointAt(next).x)==column;++next) {
            if (pointAt(next).y<pointAt(low).y) low=next;
            if (pointAt(next).y>pointAt(high).y) high=next;
        }
        if (low>high) std::swap(low,high);
        if (low) path.lineTo(pointAt(low));
        if (high!=low) path.lineTo(pointAt(high));
        if (next==count && high!=count-1) path.lineTo(pointAt(count-1));
        first=next;
    }
}
}

#ifdef MUD_CANVAS
 #include "NativeCanvas.hpp"
#endif
#include "NativeRehearsal.hpp"
#include <sstream>
#include <map>
#ifdef MUD_VULKAN
 #include "VulkanShader.hpp"
#elif defined(MUD_SHADER)
 #include "NativeShader.hpp"
#endif

// Included after Processor. The compiler checks the finite, ordered scene.
// Decode its geometry once. Only the message thread owns paths and images.
namespace mud::host {

static String parameterUnit(size_t index) {
    const String unit(parameters[index].unit);
    return unit == "Float" || parameters[index].count ? String() : " " + unit;
}

// Transparent hit regions are independent of painting. A parameter can be
// drawn anywhere and can have more than one editing surface in a scene.
class SceneControl final : public juce::Component {
public:
    enum class Mode { rotary, horizontal, vertical, menu };
    SceneControl(Processor& p, NativeActions& edits, size_t i, Rectangle<float> area,
                 Mode interaction, size_t y = parameterCount)
        : index(i), bounds(area), source(p), actions(edits), param(*p.controls[i]),
          mode(interaction), paired(y) {
        setComponentID(parameters[i].id);
        setTitle(String::fromUTF8(parameters[i].label));
        setDescription(parameters[i].id);
        setWantsKeyboardFocus(true);
        setMouseClickGrabsKeyboardFocus(false);
        setMouseCursor(mode == Mode::menu ? MouseCursor::PointingHandCursor :
                       paired < parameterCount ? MouseCursor::CrosshairCursor :
                       mode == Mode::horizontal ? MouseCursor::LeftRightResizeCursor :
                       MouseCursor::UpDownResizeCursor);
    }

    ~SceneControl() override { finish(); }
    void finish() {
        if (std::exchange(dragging, false)) actions.finish(index, paired);
    }
    void dismissEntry() {
        if (entry) entry->setVisible(false);
    }
    void mouseDown(const MouseEvent& e) override {
        if (e.mods.isPopupMenu()) return showEntry();
        if (!e.mods.isLeftButtonDown()) return;
        if (dragging) return;
        if (e.getNumberOfClicks() >= 2 || e.mods.isAltDown()) {
            if (!actions.begin(index, paired)) return;
            source.set(index, parameters[index].initial);
            if (paired < parameterCount) source.set(paired, parameters[paired].initial);
            actions.finish(index, paired);
            repaint();
            return;
        }
        if (mode == Mode::menu) return showMenu();
        if (!actions.begin(index, paired)) return;
        dragging = true;
        previous = e.position;
        target = param.getValue();
        if (paired < parameterCount) targetY = source.controls[paired]->getValue();
        if (mode != Mode::rotary && !e.mods.isShiftDown()) {
            target = mode == Mode::horizontal ? e.position.x / std::max(1, getWidth())
                                              : 1.f - e.position.y / std::max(1, getHeight());
            targetY = 1.f - e.position.y / std::max(1, getHeight());
            moveDrag();
        }
    }
    void mouseDrag(const MouseEvent& e) override {
        if (!dragging) return;
        const auto delta = (e.position - previous) * (e.mods.isShiftDown() ? .1f : 1.f);
        previous = e.position;
        if (mode == Mode::rotary) target -= delta.y / 180.f;
        else if (mode == Mode::horizontal) target += delta.x / std::max(1, getWidth());
        else target -= delta.y / std::max(1, getHeight());
        targetY -= delta.y / std::max(1, getHeight());
        moveDrag();
    }
    void mouseUp(const MouseEvent&) override { finish(); }
    void focusLost(FocusChangeType) override { finish(); repaint(); }
    void focusGained(FocusChangeType cause) override {
        keyboardFocus = cause != focusChangedByMouseClick;
        repaint();
    }
    void paint(Graphics& g) override {
        if (paired < parameterCount) {
            const auto x = param.getValue() * getWidth();
            const auto y = (1.f - source.controls[paired]->getValue()) * getHeight();
            g.setColour(Colour(0x7597edce));
            g.drawLine(x, 0, x, float(getHeight()));
            g.drawLine(0, y, float(getWidth()), y);
            g.setColour(Colour(0xffa1f8cd));
            g.fillEllipse(x - 6, y - 6, 12.f, 12.f);
            g.drawEllipse(x - 10, y - 10, 20.f, 20.f, 1.f);
        }
        if (keyboardFocus && hasKeyboardFocus(false)) {
            g.setColour(Colours::black);
            g.drawRect(getLocalBounds(), 3);
            g.setColour(Colours::white);
            g.drawRect(getLocalBounds().reduced(1), 1);
        }
    }
    bool keyPressed(const KeyPress& key) override {
        const int code = key.getKeyCode();
        const auto& p = parameters[index];
        const float step = p.step>0 ? p.step/(p.maximum-p.minimum) : p.count ? 1.f / (p.count - 1)
                                   : (key.getModifiers().isShiftDown() ? 0.001f : 0.01f);
        if (mode == Mode::menu && (code == KeyPress::returnKey || code == KeyPress::spaceKey)) showMenu();
        else if (code == KeyPress::returnKey) showEntry();
        else if (code == KeyPress::homeKey) moveTo(0);
        else if (code == KeyPress::endKey) moveTo(1);
        else if (code == KeyPress::leftKey || code == KeyPress::downKey) moveTo(param.getValue() - step);
        else if (code == KeyPress::rightKey || code == KeyPress::upKey) moveTo(param.getValue() + step);
        else if (code == KeyPress::pageUpKey) moveTo(param.getValue() + (p.count ? step : 10 * step));
        else if (code == KeyPress::pageDownKey) moveTo(param.getValue() - (p.count ? step : 10 * step));
        else if (code == KeyPress::backspaceKey || code == KeyPress::deleteKey) edit(p.initial);
        else return false;
        return true;
    }

    const size_t index;
    const Rectangle<float> bounds;

private:
    String exactText() const {
        const auto& p = parameters[index];
        const float value = source.read(index);
        if (p.count) return String::fromUTF8(p.choices[p.index(value)].label);
        if (p.minimum <= 0 && p.maximum >= 0 && param.convertFrom0to1(param.convertTo0to1(0)) == value)
            return "0";
        if (std::abs(value) < 1000000.f && std::trunc(value) == value) return String(int(value));
        // The minimum host OS predates floating-point std::to_chars.
        // Try increasing precision only on demand, outside the paint loop.
        std::ostringstream out;
        out.imbue(std::locale::classic());
        for (int digits = 1; digits <= std::numeric_limits<float>::max_digits10; ++digits) {
            out.str({});
            out.precision(digits);
            out << value;
            const String candidate(out.str());
            const float parsed = candidate.getFloatValue();
            // A short physical value can round-trip through the host even
            // when its normalisation adds a last-bit error in physical units.
            if (parsed == value || (parsed >= p.minimum && parsed <= p.maximum
                && param.convertFrom0to1(param.convertTo0to1(parsed)) == value))
                return candidate;
        }
        return String(value);
    }

    bool enter(String input) {
        const auto& p = parameters[index];
        input = input.trim();
        for (int i = 0; i < p.count; ++i) {
            if (input.equalsIgnoreCase(p.choices[i].label)) {
                edit(p.choices[i].value);
                return true;
            }
        }
        const auto unit = parameterUnit(index).trim();
        if (unit.isNotEmpty() && input.endsWithIgnoreCase(unit))
            input = input.dropLastCharacters(unit.length()).trimEnd();
        std::istringstream stream(input.toStdString());
        stream.imbue(std::locale::classic());
        double value;
        if (!(stream >> value) || !stream.eof() || !std::isfinite(value)) return false;
        if (p.count && p.choices[p.index(float(value))].value != float(value)) return false;
        edit(value);
        return true;
    }

    void showEntry() {
        auto* parent = getParentComponent();
        if (!parent || dragging) return;
        if (!entry) {
            entry = std::make_unique<TextEditor>();
            entry->setComponentID("entry." + getComponentID());
            entry->setTitle(getTitle() + parameterUnit(index));
            entry->setJustification(Justification::centred);
            entry->setInputRestrictions(160);
            entry->onReturnKey = [this] {
                if (!entry->isVisible()) return;
                if (!enter(entry->getText())) {
                    entry->setColour(TextEditor::focusedOutlineColourId, Colours::red);
                    entry->selectAll();
                    return;
                }
                dismissEntry();
                grabKeyboardFocus();
            };
            entry->onEscapeKey = [this] { dismissEntry(); grabKeyboardFocus(); };
            entry->onFocusLost = [this] {
                if (!entry->hasKeyboardFocus(true)) dismissEntry();
            };
        }
        entry->removeColour(TextEditor::focusedOutlineColourId);
        entry->setText(exactText(), false);
        entry->setBounds(getBounds().withSizeKeepingCentre(146, 28).constrainedWithin(parent->getLocalBounds()));
        parent->addAndMakeVisible(*entry);
        entry->toFront(true);
        entry->selectAll();
    }

    void showMenu() {
        const auto& p = parameters[index];
        PopupMenu menu;
        const int selected = p.index(source.read(index));
        for (int i = 0; i < p.count; ++i)
            menu.addItem(i + 1, String::fromUTF8(p.choices[i].label), true, i == selected);
        auto options = PopupMenu::Options().withTargetComponent(*this).withDeletionCheck(*this)
                                           .withMinimumWidth(getWidth());
        menu.showMenuAsync(options, [safe = Component::SafePointer<SceneControl>(this)](int item) {
            if (safe && item > 0) safe->edit(parameters[safe->index].choices[item - 1].value);
        });
    }

    float physical(size_t i, float normalized) const {
        const auto value = source.controls[i]->convertFrom0to1(std::clamp(normalized, 0.f, 1.f));
        const auto& p = parameters[i];
        return p.count ? p.choices[roundToInt(value)].value : value;
    }
    void moveDrag() {
        target = std::clamp(target, 0.f, 1.f);
        if (paired < parameterCount) {
            targetY = std::clamp(targetY, 0.f, 1.f);
            source.set(paired, physical(paired, targetY));
        }
        moveTo(target);
    }
    void moveTo(float normalized) { edit(physical(index, normalized)); }
    void edit(double physical) {
        if (!std::isfinite(physical)) return;
        if (!dragging && !actions.begin(index)) return;
        source.set(index, physical);
        if (!dragging) actions.finish(index);
        repaint();
    }

    // Choice ranges use consecutive indices for increment/decrement. The
    // spoken value is the actual label, never the implementation's index.
    struct AccessibleValue final : AccessibilityValueInterface {
        explicit AccessibleValue(SceneControl& c) : control(c) {}
        bool isReadOnly() const override { return false; }
        double getCurrentValue() const override {
            const float v = control.source.read(control.index);
            return spec.count ? spec.index(v) : v;
        }
        String getCurrentValueAsString() const override {
            return control.exactText() + parameterUnit(control.index);
        }
        AccessibleValueRange getRange() const override {
            if (spec.count) return {{0., double(spec.count - 1)}, 1.};
            return {{spec.minimum, spec.maximum}, spec.step>0 ? double(spec.step) : (double(spec.maximum) - spec.minimum) / 100.};
        }
        void setValue(double v) override {
            if (!std::isfinite(v)) return;
            if (spec.count) v = spec.choices[roundToInt(std::clamp(v, 0., double(spec.count - 1)))].value;
            control.edit(v);
        }
        void setValueAsString(const String& text) override { control.enter(text); }
        SceneControl& control;
        const Parameter& spec = parameters[control.index];
    };

    std::unique_ptr<AccessibilityHandler> createAccessibilityHandler() override {
        AccessibilityActions events;
        if (mode == Mode::menu) {
            events.addAction(AccessibilityActionType::showMenu, [this] { showMenu(); });
            events.addAction(AccessibilityActionType::press, [this] { showMenu(); });
        }
        return std::make_unique<AccessibilityHandler>(*this,
            mode == Mode::menu ? AccessibilityRole::comboBox : AccessibilityRole::slider,
            events, AccessibilityHandler::Interfaces{std::make_unique<AccessibleValue>(*this)});
    }

    Processor& source;
    NativeActions& actions;
    RangedAudioParameter& param;
    std::unique_ptr<TextEditor> entry;
    const Mode mode;
    const size_t paired;
    juce::Point<float> previous;
    float target = 0, targetY = 0;
    bool dragging = false, keyboardFocus = false;
};

class SceneButton final : public ToggleButton {
public:
    static String actionAccessibleTitle(const String& action) {
        if (action == "saveA")       return "Save A";
        if (action == "saveB")       return "Save B";
        if (action == "recallA")     return "Recall A";
        if (action == "recallB")     return "Recall B";
        if (action == "undo")        return "Undo";
        if (action == "redo")        return "Redo";
        if (action == "sampleOpen")  return "Load Sample";
        if (action == "sampleClear") return "Clear Sample";
        return action;
    }

    SceneButton(Processor& source, NativeActions& edits, const var& node, size_t i, Rectangle<float> area)
        : bounds(area), index(i), toggle(node["type"] == "Toggle"), processor(source) {
        const auto action = node["action"].toString();
        setClickingTogglesState(false);
        setToggleable(toggle);
        setComponentID(node.getProperty("id", index < parameterCount ? String(parameters[index].id) : action).toString());
        const String fallbackTitle = index < parameterCount
            ? String::fromUTF8(parameters[index].label)
            : actionAccessibleTitle(action);
        setMouseClickGrabsKeyboardFocus(false);
        setTitle(node.getProperty("label", fallbackTitle).toString());
        if (toggle) setDescription(parameters[index].id);
        sync();
        onClick = [this, &source, &edits, action, value = float(node["value"])] {
            if (index == parameterCount) edits.perform(action);
            else if (edits.begin(index)) {
                const auto& p = parameters[index];
                source.set(index, toggle ? (isOn() ? p.minimum : p.maximum) : value);
                edits.finish(index);
            }
            sync();
            repaint();
        };
    }
    bool isOn() const { return processor.controls[index]->getValue() >= .5f; }
    void sync() {
        if (toggle) setToggleState(isOn(), dontSendNotification);
    }
    std::unique_ptr<AccessibilityHandler> createAccessibilityHandler() override {
        if (!toggle) return Button::createAccessibilityHandler();
        // Host automation may arrive before the next frame or while hidden.
        // AX queries must observe the parameter directly, just like sliders.
        struct Switch final : AccessibilityHandler {
            explicit Switch(SceneButton& b)
              : AccessibilityHandler(b, AccessibilityRole::toggleButton,
                    AccessibilityActions{}.addAction(AccessibilityActionType::press, [&b] { b.triggerClick(); })), button(b) {}
            AccessibleState getCurrentState() const override {
                const auto state = AccessibilityHandler::getCurrentState().withCheckable();
                return button.isOn() ? state.withChecked() : state;
            }
            SceneButton& button;
        };
        return std::make_unique<Switch>(*this);
    }
    bool keyPressed(const KeyPress& key) override {
        if (key.isKeyCode(KeyPress::spaceKey)) { triggerClick(); return true; }
        return Button::keyPressed(key);
    }
    void paintButton(Graphics& g, bool, bool) override {
        if (hasKeyboardFocus(false)) {
            g.setColour(Colours::black);
            g.drawRect(getLocalBounds(), 3);
            g.setColour(Colours::white);
            g.drawRect(getLocalBounds().reduced(1), 1);
        }
    }
    const Rectangle<float> bounds;
    const size_t index;
    const bool toggle;
    Processor& processor;
};

struct SceneNode {
    SceneNode(const var& n, [[maybe_unused]] Processor& owner, [[maybe_unused]] size_t ordinal)
        : type(n["type"].toString()), bounds(float(n["x"]), float(n["y"]), float(n["width"]), float(n["height"])),
          fill(sceneColour(n["fill"])), end(sceneColour(n["endColor"], fill)),
          ink(sceneColour(n["color"], Colours::white)), stroke(sceneColour(n["stroke"])),
          thickness(n.getProperty("strokeWidth", 1.f)),
          source(n["source"].toString()), metric(n["metric"].toString()),
          channel(n["channel"].toString()), text(n["text"].toString()), status(n["status"].toString()),
          decimals(n.getProperty("decimals", 1)), tapIndex(n["tapIndex"]) {
        const auto id = n["bind"].toString();
        for (size_t i = 0; i < parameterCount; ++i)
            if (id == parameters[i].id) { index = i; break; }

        if (type == "Spectrum") {
            minDb = float(n.getProperty("minDb", -96.f));
            maxDb = float(n.getProperty("maxDb", 0.f));
            shape.preallocateSpace(AnalysisFrame::bins * 3 + 16);
        } else if (type == "Box") {
            const float radius = n["radius"];
            if (radius > 0) shape.addRoundedRectangle(bounds, radius);
            else shape.addRectangle(bounds);
        } else if (type == "Ellipse") {
            shape.addEllipse(bounds);
        } else if (type == "Path") {
            shape = Drawable::parseSVGPath(n["d"].toString());
            shape.applyTransform(AffineTransform::translation(bounds.getX(), bounds.getY()));
        } else if (type == "Image" || type == "Mesh") {
            asset = std::make_unique<NativeAsset>(n, ink);
        } else if (type == "Shader") {
#ifdef MUD_SHADER
            // Only the message thread leases programs. Overlapping editors
            // need separate mutable state, even for the same scene node.
            auto& programs = owner.shaderPrograms;
            if (programs.size() <= ordinal) programs.resize(ordinal + 1);
            auto& entry = programs[ordinal];
            if (!entry || entry.use_count() != 1 || !entry->compiled)
                entry = std::make_shared<ShaderProgram>();
           #ifdef MUD_VULKAN
            shader = std::make_unique<NativeShader>(n["spirv"].toString(), n, entry);
           #else
            shader = std::make_unique<NativeShader>(source, n, entry);
           #endif
#endif
        } else if (type == "Text" || type == "Readout" || type == "Value") {
            const auto align = n["align"].toString();
            justification = align == "right" ? Justification::centredRight
                           : align == "center" ? Justification::centred : Justification::centredLeft;
            auto options = FontOptions(float(n.getProperty("fontSize", 16)),
                                       int(n["weight"]) >= 600 ? Font::bold : Font::plain);
            if (n.hasProperty("fontFamily")) options = options.withName(n["fontFamily"].toString());
            font = Font(options);
            if (n.hasProperty("suffix")) suffix = n["suffix"].toString();
            else if (index < parameterCount) suffix = parameterUnit(index);
            else if (metric == "peakHz") suffix = " Hz";
            else if (metric == "rms" || metric == "peak" || metric == "monoLoss") suffix = " dB";
        }
    }

    void drawShape(Graphics& g) const {
        if (!fill.isTransparent() || !end.isTransparent()) {
            if (fill == end) g.setColour(fill);
            else g.setGradientFill(ColourGradient(fill, 0, bounds.getY(), end, 0, bounds.getBottom(), false));
            g.fillPath(shape);
        }
        const PathStrokeType pen(thickness, PathStrokeType::curved, PathStrokeType::rounded);
        if (!stroke.isTransparent() && thickness > 0) {
            g.setColour(stroke);
            g.strokePath(shape, pen);
        }
    }

    String label(Processor& processor, const AnalysisFrame* frame) const {
#ifdef MUD_HAS_SAMPLE
        if (status == "sample") {
            const auto label = processor.samples.description();
            return label.isEmpty() ? text : label;
        }
#endif
        if (type == "Text") return text;
        float value = 0;
        if (type == "Value") {
            const auto& p = parameters[index];
            value = processor.read(index);
            if (p.count) return String::fromUTF8(p.choices[p.index(value)].label) + suffix;
        } else if (source == "tap") {
            value = processor.observations.read(tapIndex);
        } else {
            if (!frame || !frame->live) return String::charToString(0x2014);
            const auto& level = source == "input" ? frame->inputLevels : frame->outputLevels;
            if (metric == "correlation" && !level.hasCorrelation)
                return String::charToString(0x2014);
            if (metric == "peakHz") value = level.peakHz;
            if (metric == "monoLoss") {
                if (level.monoNull) return String::charToString(0x221e) + suffix;
                value = level.monoLoss;
            }
            if (metric == "correlation") value = level.correlation;
            if (metric == "peak") value = channel == "left" ? level.peakL : channel == "right" ? level.peakR : level.peak;
            if (metric == "rms") value = channel == "left" ? level.rmsL : channel == "right" ? level.rmsR : level.rms;
        }
        return String(decimals == 0 ? std::round(value) : value, decimals) + suffix;
    }

    void draw(Graphics& g, Processor& processor, const AnalysisFrame* frame,
              const std::array<float,64>& uniforms) {
        if (type != "Path" && !g.clipRegionIntersects(bounds.expanded(thickness).getSmallestIntegerContainer()))
            return;
        if (asset) { asset->draw(g, bounds, uniforms); return; }
        if (type == "Text" || type == "Readout" || type == "Value") {
            g.setFont(font);
            g.setColour(ink);
            g.drawText(label(processor, frame), bounds, justification, false);
        } else if (type == "Spectrum" && frame && frame->live) {
            const auto& bins = source == "input" ? frame->input : source == "delta" ? frame->delta : frame->output;
            const float range = bounds.getHeight() / (maxDb - minDb);
            static const auto positions = [] {
                AnalysisFrame::Spectrum result {};
                const auto factor = 1.f / std::log2(float(result.size()-1));
                for (size_t i=1;i<result.size();++i) result[i]=std::log2(float(i))*factor;
                return result;
            }();
            shape.clear();
            plotEnvelope(shape, int(bins.size())-1, [&](int index) {
                const auto i = size_t(index+1);
                return juce::Point<float>(bounds.getX() + bounds.getWidth() * positions[i],
                                    bounds.getY() + (maxDb - std::clamp(bins[i], minDb, maxDb)) * range);
            });
            g.setColour(ink);
            g.strokePath(shape, PathStrokeType(thickness));
            if (!fill.isTransparent()) {
                shape.lineTo(bounds.getBottomRight());
                shape.lineTo(bounds.getBottomLeft());
                shape.closeSubPath();
                g.setColour(fill);
                g.fillPath(shape);
            }
        } else if (type == "Shader") {
            g.setColour(fill);
            g.fillRect(bounds);
#ifdef MUD_SHADER
            shader->draw(g, bounds);
#endif
        } else if (type != "Spectrum" && !shape.isEmpty()) drawShape(g);
    }

    String type;
    juce::Point<float> compactOffset;
    Rectangle<float> bounds;
    Colour fill, end, ink, stroke;
    float thickness, minDb = -96, maxDb = 0;
    String source, metric, channel, text, status, suffix;
    int decimals, tapIndex;
    float previousTap = 0;
    bool plot = false;
    size_t index = parameterCount;
    std::unique_ptr<NativeAsset> asset;
    Path shape;
    Font font { FontOptions(16.f) };
    Justification justification { Justification::centredLeft };
#ifdef MUD_SHADER
    std::unique_ptr<NativeShader> shader;
#endif
};

// Non-interactive text remains available to VoiceOver in a meter-only
// editor. Read the current value on demand, without speaking every frame.
class SceneLabel final : public juce::Component {
public:
    SceneLabel(const SceneNode& layer, std::function<String()> read)
        : bounds(layer.bounds), value(std::move(read)) {
        setInterceptsMouseClicks(false, false);
        if (layer.status == "sample") setTitle("Current Sample");
        else if (layer.type == "Value") setTitle(String::fromUTF8(parameters[layer.index].label));
        else if (layer.type == "Readout") setTitle((layer.source + " " + layer.channel).trim() + " " + layer.metric);
    }
    const Rectangle<float> bounds;
private:
    struct Text final : AccessibilityTextValueInterface {
        explicit Text(const SceneLabel& label) : owner(label) {}
        bool isReadOnly() const override { return true; }
        String getCurrentValueAsString() const override { return owner.value(); }
        void setValueAsString(const String&) override {}
        const SceneLabel& owner;
    };
    std::unique_ptr<AccessibilityHandler> createAccessibilityHandler() override {
        return std::make_unique<AccessibilityHandler>(*this, AccessibilityRole::staticText,
            AccessibilityActions{}, AccessibilityHandler::Interfaces{std::make_unique<Text>(*this)});
    }
    std::function<String()> value;
};

// Compact host-owned preset chrome bar rendered automatically above every plugin view.
class PresetChromeBar final : public juce::Component {
public:
    static constexpr int heightPx = 36;

    std::function<void()> onPrev;
    std::function<void()> onNext;
    std::function<void(juce::Component*)> onMenu;
    std::function<void()> onSave;

    explicit PresetChromeBar(const String& pluginTitle)
        : titleText(pluginTitle),
          prevBtn("<", "Previous Preset", "mud.preset.prev", false, false),
          menuBtn("Init", "Preset Menu", "mud.preset.menu", true, false),
          nextBtn(">", "Next Preset", "mud.preset.next", false, false),
          saveBtn("Save", "Save Preset", "mud.preset.save", false, true) {
        setComponentID("mud.preset.bar");
        setTitle("Preset Bar");
        setOpaque(true);
        prevBtn.onClick = [this] { if (onPrev) onPrev(); };
        nextBtn.onClick = [this] { if (onNext) onNext(); };
        menuBtn.onClick = [this] { if (onMenu) onMenu(&menuBtn); };
        saveBtn.onClick = [this] { if (onSave) onSave(); };
        addAndMakeVisible(prevBtn);
        addAndMakeVisible(menuBtn);
        addAndMakeVisible(nextBtn);
        addAndMakeVisible(saveBtn);
    }

    void setPresetLabel(const String& label) {
        menuBtn.setDisplayText(label);
    }

    void paint(Graphics& g) override {
        g.fillAll(Colour(0xff101723));
        g.setColour(Colour(0xff243146));
        g.fillRect(0, getHeight() - 1, getWidth(), 1);
        if (!titleBounds.isEmpty()) {
            g.setColour(Colour(0xff9fb0c8));
            g.setFont(Font(FontOptions(13.0f, Font::bold)));
            g.drawText(titleText, titleBounds, Justification::centredLeft, true);
        }
    }

    void resized() override {
        const int w = getWidth();
        const int h = getHeight();
        const int padX = 8;
        const int padY = 5;
        const int btnH = std::max(18, h - padY * 2);
        const int gap = 4;
        const int navW = 26;
        const int saveW = 48;

        const bool showTitle = w >= 400;
        const int titleW = showTitle ? std::clamp(w / 4, 84, 160) : 0;
        titleBounds = showTitle ? Rectangle<int>(padX, 0, titleW, h - 1) : Rectangle<int>{};

        const int rightEdge = w - padX;
        const int minStartX = showTitle ? (padX + titleW + 8) : padX;
        const int available = std::max(120, rightEdge - minStartX);
        const int menuW = std::clamp(available - (navW * 2 + saveW + gap * 3), 80, 320);
        const int clusterW = navW + gap + menuW + gap + navW + gap + saveW;
        const int startX = showTitle ? std::max(minStartX, rightEdge - clusterW)
                                     : std::max(padX, (w - clusterW) / 2);

        int x = startX;
        prevBtn.setBounds(x, padY, navW, btnH);
        x += navW + gap;
        menuBtn.setBounds(x, padY, menuW, btnH);
        x += menuW + gap;
        nextBtn.setBounds(x, padY, navW, btnH);
        x += navW + gap;
        saveBtn.setBounds(x, padY, saveW, btnH);
    }

private:
    class ChromeButton final : public juce::Button {
    public:
        ChromeButton(const String& text, const String& accessibleTitle, const String& cid,
                     bool menuStyle, bool accentStyle)
            : Button(text), isMenu(menuStyle), isAccent(accentStyle) {
            setComponentID(cid);
            setTitle(accessibleTitle);
            if (isMenu) setDescription(text);
            setWantsKeyboardFocus(true);
            setMouseClickGrabsKeyboardFocus(false);
            setMouseCursor(MouseCursor::PointingHandCursor);
        }

        void setDisplayText(const String& text) {
            if (getButtonText() == text) return;
            setButtonText(text);
            if (isMenu) setDescription(text);
            repaint();
            if (auto* handler = getAccessibilityHandler())
                handler->notifyAccessibilityEvent(AccessibilityEvent::titleChanged);
        }

        bool keyPressed(const KeyPress& key) override {
            if (key.isKeyCode(KeyPress::spaceKey) || key.isKeyCode(KeyPress::returnKey)) {
                triggerClick();
                return true;
            }
            return Button::keyPressed(key);
        }

        void paintButton(Graphics& g, bool highlighted, bool down) override {
            const auto r = getLocalBounds().toFloat().reduced(0.5f);
            const Colour bg = down ? Colour(0xff2c3b52)
                            : highlighted ? Colour(0xff233044)
                            : Colour(0xff182232);
            g.setColour(bg);
            g.fillRoundedRectangle(r, 5.0f);
            g.setColour(highlighted ? Colour(0xff3b4f6e) : Colour(0xff29384f));
            g.drawRoundedRectangle(r, 5.0f, 1.0f);

            g.setFont(Font(FontOptions(12.5f, isAccent ? Font::bold : Font::plain)));
            g.setColour(isAccent ? Colour(0xff80d9ee) : Colour(0xffeef3fa));
            if (isMenu) {
                const int chevronSpace = 18;
                g.drawText(getButtonText(), getLocalBounds().withTrimmedLeft(8).withTrimmedRight(chevronSpace),
                           Justification::centredLeft, true);
                const float cx = float(getWidth() - 10);
                const float cy = float(getHeight()) * 0.5f;
                Path chevron;
                chevron.startNewSubPath(cx - 3.5f, cy - 1.5f);
                chevron.lineTo(cx, cy + 2.5f);
                chevron.lineTo(cx + 3.5f, cy - 1.5f);
                g.setColour(Colour(0xff80d9ee));
                g.strokePath(chevron, PathStrokeType(1.4f, PathStrokeType::mitered, PathStrokeType::rounded));
            } else {
                g.drawText(getButtonText(), getLocalBounds(), Justification::centred, false);
            }

            if (hasKeyboardFocus(false)) {
                g.setColour(Colours::black);
                g.drawRoundedRectangle(r, 5.0f, 2.5f);
                g.setColour(Colours::white);
                g.drawRoundedRectangle(r.reduced(1.0f), 4.0f, 1.0f);
            }
        }

    private:
        const bool isMenu;
        const bool isAccent;
    };

    String titleText;
    Rectangle<int> titleBounds;
    ChromeButton prevBtn;
    ChromeButton menuBtn;
    ChromeButton nextBtn;
    ChromeButton saveBtn;
};

class Editor final : public AudioProcessorEditor, private Timer
#ifdef MUD_HAS_SAMPLE
    , public FileDragAndDropTarget
#endif
{
    std::unique_ptr<FileChooser> chooser;
    using SafeEditor = Component::SafePointer<Editor>;
    String lastPreset, lastSample;
    unsigned presetRevision = 0;
    bool tracksSample = false;

    struct PresetMenuBranch {
        std::map<String, PresetMenuBranch> folders;
        std::vector<std::pair<int, const PresetEntry*>> items;

        void insert(const String& category, int menuId, const PresetEntry* entry) {
            if (category.isEmpty()) {
                items.emplace_back(menuId, entry);
                return;
            }
            const int slash = category.indexOfChar('/');
            if (slash < 0) {
                folders[category].items.emplace_back(menuId, entry);
            } else {
                const auto head = category.substring(0, slash);
                const auto tail = category.substring(slash + 1);
                folders[head].insert(tail, menuId, entry);
            }
        }

        void populate(PopupMenu& menu, const String& activeId) const {
            for (const auto& [folderName, branch] : folders) {
                PopupMenu sub;
                branch.populate(sub, activeId);
                menu.addSubMenu(folderName, sub);
            }
            for (const auto& [menuId, entry] : items)
                menu.addItem(menuId, entry->name, true, entry->id == activeId);
        }
    };

    void syncPresetChrome() {
        presetRevision = source.presetRevision();
        lastPreset = source.presetLabel();
        presetBar.setPresetLabel(lastPreset);
    }

    void applyPresetValues(const Values& values, bool programChanged) {
        actions.applyValuesAtomic(values);
        source.updateHostDisplay(programChanged
            ? AudioProcessor::ChangeDetails{}.withProgramChanged(true)
            : AudioProcessor::ChangeDetails{}.withNonParameterStateChanged(true));
        syncPresetChrome();
        for (auto& button : buttons) button->sync();
        repaint();
    }

    void showPresetError(const String& title, const String& message) {
        AlertWindow::showMessageBoxAsync(MessageBoxIconType::WarningIcon, title, message);
    }

    void performSaveAs(const String& name, const String& category, bool allowOverwrite) {
        String err;
        const auto res = source.presets.saveUserPresetAs(name, category, source.currentValues(), allowOverwrite, &err);
        if (res == SavePresetResult::Saved) {
            source.updateHostDisplay(AudioProcessor::ChangeDetails{}.withNonParameterStateChanged(true));
            syncPresetChrome();
            repaint();
            return;
        }
        if (res == SavePresetResult::AlreadyExists) {
            AlertWindow::showOkCancelBox(
                MessageBoxIconType::QuestionIcon,
                "Overwrite Preset",
                "A preset named '" + name + "' already exists. Overwrite it?",
                "Overwrite", "Cancel", this,
                ModalCallbackFunction::create([safe = SafeEditor(this), name, category](int result) {
                    if (safe && result == 1) safe->performSaveAs(name, category, true);
                }));
            return;
        }
        showPresetError("Could Not Save Preset", err.isNotEmpty() ? err : String("Failed to save preset."));
    }

    void showSaveAsDialog() {
        const auto active = source.presets.getActiveState();
        const auto defaultName = active.scope == PresetScope::Init ? String("My Preset") : active.name;
        auto* dlg = new AlertWindow("Save Preset As", "Enter a name and optional category (e.g. Bass or Synth/Pads).",
                                    MessageBoxIconType::NoIcon, this);
        dlg->addTextEditor("name", defaultName, "Preset name:");
        dlg->addTextEditor("category", active.category, "Category (optional):");
        dlg->addButton("Save", 1, KeyPress(KeyPress::returnKey));
        dlg->addButton("Cancel", 0, KeyPress(KeyPress::escapeKey));
        dlg->enterModalState(true, ModalCallbackFunction::create([safe = SafeEditor(this), dlg](int result) {
            if (!safe || result != 1) return;
            const auto name = dlg->getTextEditorContents("name").trim();
            const auto category = dlg->getTextEditorContents("category").trim();
            safe->performSaveAs(name, category, false);
        }), true);
    }

    void showRenameDialog() {
        if (!source.presets.canRenameOrDeleteActive()) return;
        const auto active = source.presets.getActiveState();
        auto* dlg = new AlertWindow("Rename Preset", "Enter a new name for '" + active.name + "'.",
                                    MessageBoxIconType::NoIcon, this);
        dlg->addTextEditor("name", active.name, "New name:");
        dlg->addButton("Rename", 1, KeyPress(KeyPress::returnKey));
        dlg->addButton("Cancel", 0, KeyPress(KeyPress::escapeKey));
        dlg->enterModalState(true, ModalCallbackFunction::create([safe = SafeEditor(this), dlg](int result) {
            if (!safe || result != 1) return;
            const auto newName = dlg->getTextEditorContents("name").trim();
            String err;
            const auto res = safe->source.presets.renameActiveUserPreset(newName, &err);
            if (res == SavePresetResult::Saved) {
                safe->source.updateHostDisplay(AudioProcessor::ChangeDetails{}.withNonParameterStateChanged(true));
                safe->syncPresetChrome();
                safe->repaint();
            } else {
                safe->showPresetError("Could Not Rename Preset", err.isNotEmpty() ? err : String("Rename failed."));
            }
        }), true);
    }

    void confirmDeletePreset() {
        if (!source.presets.canRenameOrDeleteActive()) return;
        const auto active = source.presets.getActiveState();
        AlertWindow::showOkCancelBox(
            MessageBoxIconType::WarningIcon,
            "Delete Preset",
            "Delete user preset '" + active.name + "'?",
            "Delete", "Cancel", this,
            ModalCallbackFunction::create([safe = SafeEditor(this)](int result) {
                if (!safe || result != 1) return;
                String err;
                if (safe->source.presets.deleteActiveUserPreset(&err)) {
                    safe->source.updateHostDisplay(AudioProcessor::ChangeDetails{}.withNonParameterStateChanged(true));
                    safe->syncPresetChrome();
                    safe->repaint();
                } else {
                    safe->showPresetError("Could Not Delete Preset", err.isNotEmpty() ? err : String("Delete failed."));
                }
            }));
    }

    void importExportPresetFile(bool isExport) {
        auto folder = source.presets.userDirectory();
        if (isExport) folder.createDirectory();
        chooser = std::make_unique<FileChooser>(isExport ? "Export Preset" : "Import Preset", folder, "*.mudpreset");
        const int flags = FileBrowserComponent::canSelectFiles | (isExport
            ? (FileBrowserComponent::saveMode | FileBrowserComponent::warnAboutOverwriting)
            : FileBrowserComponent::openMode);
        chooser->launchAsync(flags, [safe = SafeEditor(this), isExport](const FileChooser& fc) {
            if (!safe || fc.getResult() == File{}) return;
            const auto file = isExport ? fc.getResult().withFileExtension("mudpreset") : fc.getResult();
            String err;
            if (isExport) {
                if (!safe->source.presets.exportToFile(file, safe->source.currentValues(), &err))
                    safe->showPresetError("Could Not Export Preset", err);
            } else {
                Values next {};
                if (safe->source.presets.importFromFile(file, next, &err))
                    safe->applyPresetValues(next, false);
                else
                    safe->showPresetError("Could Not Import Preset", err);
            }
        });
    }

    void stepPreset(int delta) {
        Values next {};
        if (source.presets.stepPreset(delta, next)) {
            const auto scope = source.presets.getActiveState().scope;
            applyPresetValues(next, scope == PresetScope::Init || scope == PresetScope::Factory);
        }
    }

    void loadInitPreset() {
        Values next {};
        source.presets.loadInit(next);
        applyPresetValues(next, true);
    }

    void savePreset() {
        String err;
        const auto res = source.presets.saveCurrentUserPreset(source.currentValues(), &err);
        if (res == SavePresetResult::Saved) {
            source.updateHostDisplay(AudioProcessor::ChangeDetails{}.withNonParameterStateChanged(true));
            syncPresetChrome();
            repaint();
        } else if (res == SavePresetResult::NeedsSaveAs) {
            showSaveAsDialog();
        } else {
            showPresetError("Could Not Save Preset", err);
        }
    }

    void copyPresetToClipboard() {
        SystemClipboard::copyTextToClipboard(source.presets.exportToClipboardText(source.currentValues()));
    }

    void pastePresetFromClipboard() {
        Values next {};
        String err;
        if (source.presets.importFromJsonText(SystemClipboard::getTextFromClipboard(), next, &err))
            applyPresetValues(next, false);
        else
            showPresetError("Could Not Paste Preset", err.isNotEmpty() ? err : String("Clipboard does not contain a valid preset."));
    }

    void showPresetMenu(juce::Component* target) {
        source.presets.rescanUserPresets();
        const auto active = source.presets.getActiveState();
        const auto factoryList = source.presets.getFactoryPresets();
        const auto userList = source.presets.getUserPresets();

        enum MenuCmd {
            kCmdInit = 1,
            kCmdSave,
            kCmdSaveAs,
            kCmdRename,
            kCmdDelete,
            kCmdCopy,
            kCmdPaste,
            kCmdImport,
            kCmdExport,
            kCmdReveal,
            kCmdRescan,
            kCatalogBase = 1000
        };

        std::vector<String> idLookup;
        auto allocCatalogId = [&](const String& presetId) -> int {
            const int id = kCatalogBase + int(idLookup.size());
            idLookup.push_back(presetId);
            return id;
        };

        PopupMenu menu;
        menu.addItem(kCmdInit, "Init", true, active.scope == PresetScope::Init);

        if (!factoryList.empty()) {
            menu.addSeparator();
            menu.addSectionHeader("Factory");
            PresetMenuBranch root;
            for (const auto& entry : factoryList)
                root.insert(entry.category, allocCatalogId(entry.id), &entry);
            root.populate(menu, active.id);
        }

        menu.addSeparator();
        menu.addSectionHeader("User");
        if (userList.empty()) {
            menu.addItem(-1, "(No user presets)", false, false);
        } else {
            PresetMenuBranch root;
            for (const auto& entry : userList)
                root.insert(entry.category, allocCatalogId(entry.id), &entry);
            root.populate(menu, active.id);
        }

        const bool isUser = source.presets.canRenameOrDeleteActive();
        menu.addSeparator();
        menu.addItem(kCmdSave, source.presets.canSaveInPlace() ? "Save" : "Save...", true, false);
        menu.addItem(kCmdSaveAs, "Save As...", true, false);
        menu.addItem(kCmdRename, "Rename...", isUser, false);
        menu.addItem(kCmdDelete, "Delete...", isUser, false);

        menu.addSeparator();
        menu.addItem(kCmdCopy, "Copy Preset", true, false);
        menu.addItem(kCmdPaste, "Paste Preset", true, false);

        menu.addSeparator();
        menu.addItem(kCmdImport, "Import Preset...", true, false);
        menu.addItem(kCmdExport, "Export Preset...", true, false);

        menu.addSeparator();
       #if JUCE_MAC
        menu.addItem(kCmdReveal, "Reveal in Finder", true, false);
       #elif JUCE_WINDOWS
        menu.addItem(kCmdReveal, "Show in Explorer", true, false);
       #else
        menu.addItem(kCmdReveal, "Open Presets Folder", true, false);
       #endif
        menu.addItem(kCmdRescan, "Rescan Presets", true, false);

        auto options = PopupMenu::Options().withParentComponent(this).withDeletionCheck(*this);
        if (target != nullptr) options = options.withTargetComponent(*target).withMinimumWidth(target->getWidth());
        menu.showMenuAsync(options,
            [safe = SafeEditor(this), ids = std::move(idLookup)](int chosen) {
                if (!safe || chosen <= 0) return;
                if (chosen >= kCatalogBase) {
                    const size_t idx = size_t(chosen - kCatalogBase);
                    if (idx < ids.size()) {
                        Values next {};
                        if (safe->source.presets.loadById(ids[idx], next)) {
                            const auto scope = safe->source.presets.getActiveState().scope;
                            safe->applyPresetValues(next, scope == PresetScope::Init || scope == PresetScope::Factory);
                        }
                    }
                    return;
                }
                switch (chosen) {
                    case kCmdInit:   safe->loadInitPreset(); break;
                    case kCmdSave:   safe->savePreset(); break;
                    case kCmdSaveAs: safe->showSaveAsDialog(); break;
                    case kCmdRename: safe->showRenameDialog(); break;
                    case kCmdDelete: safe->confirmDeletePreset(); break;
                    case kCmdCopy:   safe->copyPresetToClipboard(); break;
                    case kCmdPaste:  safe->pastePresetFromClipboard(); break;
                    case kCmdImport: safe->importExportPresetFile(false); break;
                    case kCmdExport: safe->importExportPresetFile(true); break;
                    case kCmdReveal: safe->source.presets.revealUserPresetsFolder(); break;
                    case kCmdRescan: safe->source.presets.rescanUserPresets(); safe->syncPresetChrome(); safe->repaint(); break;
                    default: break;
                }
            });
    }
#ifdef MUD_HAS_SAMPLE
    void openSample(const String& path) {
        source.samples.open(path,[safe=SafeEditor(this)] {
            if (safe) {
                safe->source.updateHostDisplay(AudioProcessor::ChangeDetails{}.withNonParameterStateChanged(true));
                safe->repaint();
            }
        });
    }
    bool isInterestedInFileDrag(const StringArray& paths) override {
        return paths.size()==1 && File(paths[0]).hasFileExtension("wav;aiff;aif");
    }
    void filesDropped(const StringArray& paths,int,int) override {
        if (isInterestedInFileDrag(paths)) openSample(paths[0]);
    }
    void chooseSample() {
        chooser=std::make_unique<FileChooser>("Load sample",File{},"*.wav;*.aif;*.aiff");
        chooser->launchAsync(FileBrowserComponent::openMode | FileBrowserComponent::canSelectFiles,
            [safe=SafeEditor(this)](const FileChooser& fc) {
                if (safe && fc.getResult()!=File{}) safe->openSample(fc.getResult().getFullPathName());
            });
    }
#endif
public:
    explicit Editor(Processor& p) : AudioProcessorEditor(p), source(p), presetBar(p.getName()) {
        static const auto scene = JSON::parse(String::fromUTF8(MUDScene::editor_json, MUDScene::editor_jsonSize));
        setComponentID("mud-native");
        setMouseClickGrabsKeyboardFocus(false);
        setTitle(p.getName());
        setFocusContainerType(FocusContainerType::keyboardFocusContainer);
        actions.enableHistory();
        presetBar.onPrev = [this] { stepPreset(-1); };
        presetBar.onNext = [this] { stepPreset(1); };
        presetBar.onMenu = [this](juce::Component* target) { showPresetMenu(target); };
        presetBar.onSave = [this] { savePreset(); };
        addAndMakeVisible(presetBar);
        syncPresetChrome();

        width = wideWidth = scene["width"];
        height = wideHeight = scene["height"];
        compactWidth = scene["compactWidth"];
        compactHeight = scene["compactHeight"];
        background = sceneColour(scene["background"], Colours::black);
        setOpaque(background.isOpaque());
        int cadence = 0;
        waveform = scene.getProperty("canvasSamples", false);
        fft = unsigned(int(scene.getProperty("canvasSpectra",bool(scene["canvasFFT"]) ? int(shader::All) : 0)));
        if (auto* nodes = scene["nodes"].getArray()) {
            layers.reserve(size_t(nodes->size()));
            for (const auto& n : *nodes) {
                auto& node = layers.emplace_back(n, p, layers.size());
                node.compactOffset={float(n["compactX"]),float(n["compactY"])};
                const auto registerChild=[&](Component& child) {
                    if (compactWidth) offsets.emplace(&child,node.compactOffset);
                    addAndMakeVisible(child);
                };
                tracksSample |= node.status=="sample";
                if (node.type == "Shader")
                    cadence = std::max(cadence, int(n.getProperty("fps", 30)));
#ifdef MUD_CANVAS
                if (node.type=="Canvas") {
                    auto canvas = std::make_unique<NativeCanvas>(source, actions, program, n, node.bounds, uniforms);
                    canvas->sharedRepaint=[this]{ repaintShared(); };
                    registerChild(*canvas);
                    canvases.push_back(std::move(canvas));
                    if (node.index < parameterCount) watched[node.index] = true;
                    node.plot = bool(n["usesAudio"]) && !bool(n["followSpectrum"]);
                    needsAudio |= bool(n["usesAudio"]);
                    history |= bool(scene["canvasHistory"]);
                    taps |= node.source == "tap";
                    continue;
                }
#endif
                using Mode = SceneControl::Mode;
                auto attach = [&](size_t i, Mode mode, size_t paired = parameterCount, bool pointer = true) {
                    if (i >= parameterCount) return;
                    auto control = std::make_unique<SceneControl>(source, actions, i, node.bounds, mode, paired);
                    control->setInterceptsMouseClicks(pointer, false);
                    registerChild(*control);
                    targets.push_back(std::move(control));
                    watched[i] = true;
                };
                if (node.type == "Drag" || node.type == "Knob") {
                    attach(node.index, Mode::rotary);
                } else if (node.type == "Select") {
                    attach(node.index, Mode::menu);
                } else if (node.type == "Slider") {
                    attach(node.index, n["orientation"] == "vertical" ? Mode::vertical : Mode::horizontal);
                } else if (node.type == "XYPad") {
                    // One pointer edits both axes. Each axis keeps an independently
                    // focusable and accessible slider for keyboard editing.
                    size_t x = parameterCount, y = parameterCount;
                    for (size_t i = 0; i < parameterCount; ++i) {
                        if (n["bindX"].toString() == parameters[i].id) x = i;
                        if (n["bindY"].toString() == parameters[i].id) y = i;
                    }
                    attach(x, Mode::horizontal, y);
                    attach(y, Mode::vertical, parameterCount, false);
                } else if (node.type == "Action" || node.type == "Button" || node.type == "Toggle") {
                    const auto action=n["action"].toString();
                    auto button = std::make_unique<SceneButton>(source, actions, n, node.index, node.bounds);
#ifdef MUD_HAS_SAMPLE
                    if (action=="sampleOpen") button->onClick=[this]{chooseSample();};
                    if (action=="sampleClear") button->onClick=[this]{openSample({});};
#endif
#ifdef MUD_CANVAS
                    if (n.hasProperty("onClick")) {
                        // Share the compiled callback state without adding an
                        // interactive Canvas, paint layer or animation loop.
                        auto context = std::make_shared<NativeCanvas>(source, actions, program, n, node.bounds, uniforms);
                        context->sharedRepaint=[this]{ repaintShared(); };
                        button->onClick = [this, context, start = Time::getMillisecondCounterHiRes()] {
                            const double t = rehearsing ? rehearsalTime :
                                (Time::getMillisecondCounterHiRes() - start) * .001;
                            context->tick(t, 0, currentFrame());
                            context->run("onClick");
                        };
                        needsAudio |= bool(n["usesAudio"]);
                        history |= bool(scene["canvasHistory"]);
                    }
#endif
                    registerChild(*button);
                    buttons.push_back(std::move(button));
                } else if (node.type == "Text" || node.type == "Value" || node.type == "Readout") {
                    // layers is reserved for the entire scene before any references escape.
                    auto label = std::make_unique<SceneLabel>(node, [this, &node] {
                        return node.label(source, currentFrame());
                    });
                    registerChild(*label);
                    labels.push_back(std::move(label));
                }
                if (node.index < parameterCount) watched[node.index] = true;
                const bool shaderAudio = node.type=="Shader" && bool(n["gpu"].getProperty("audio",true));
               #ifdef MUD_SHADER
                if (shaderAudio) fft |= shader::spectrumDemand(n["gpu"]);
               #endif
                if (node.type == "Spectrum" || node.metric == "peakHz")
                    fft |= node.source == "input" ? shader::Input : node.source == "delta" ? shader::Delta :
                           node.type == "Spectrum" ? shader::Output : shader::PeakHz;
                taps |= node.source == "tap";
                node.plot = node.type == "Spectrum" || (node.type == "Readout" && node.source != "tap");
                needsAudio |= shaderAudio || node.plot;
            }
        }
        // Host chrome preset bar always tracks all parameters for live `*` dirty status.
        watched.fill(true);
        setResizable(true, false);
        const int alternateW = compactWidth ? compactWidth : width;
        const int alternateH = compactHeight ? compactHeight : height;
        setResizeLimits(std::max(1, std::min(width, alternateW) / 2),
                        std::max(1, std::min(height, alternateH) / 2) + PresetChromeBar::heightPx,
                        3 * std::max(width, alternateW),
                        3 * std::max(height, alternateH) + PresetChromeBar::heightPx);
        setSize(width, height + PresetChromeBar::heightPx);
#ifdef MUD_CANVAS
        // Draw-only controls observe parameter changes without repainting
        // every tick. Only linked frame callbacks or clock reads animate.
        canvasClock = bool(scene["canvasClock"]);
        if (canvasClock) cadence = std::max(cadence, 60);
        if (auto* indices = scene["canvasParams"].getArray())
            for (const auto& i : *indices)
                if (size_t(int(i)) < parameterCount) watched[size_t(int(i))] = true;
#endif
        // A GUI timer and a display refresh have independent phases. Drive
        // moving scenes from the display, keeping a watchdog for host peers
        // which never deliver a vblank notification.
        if (!rehearsing && (cadence > 0 || taps || needsAudio || bool(scene["canvasNotes"]))) {
            refresh = VBlankAttachment(this,[this] {
                lastRefresh=Time::getMillisecondCounterHiRes();
                advanceScene();
            });
            startTimer(16);
        }
        else if (!rehearsing)
            startTimer(16);
    }

    ~Editor() override {
        stopTimer();
        refresh=VBlankAttachment{};
        listen(false);
    }
    void visibilityChanged() override { listen(presented(*this)); }
    void parentHierarchyChanged() override { visibilityChanged(); }

    int getControlParameterIndex(juce::Component& control) override {
        if (auto* target = dynamic_cast<SceneControl*>(&control)) return int(target->index);
        if (auto* button = dynamic_cast<SceneButton*>(&control))
            if (button->index < parameterCount) return int(button->index);
        return -1;
    }

    void resized() override {
        const int chromeH = PresetChromeBar::heightPx;
        presetBar.setBounds(0, 0, getWidth(), chromeH);
        const int canvasH = std::max(1, getHeight() - chromeH);
        const auto fit = [&](int w, int h) { return std::min(float(getWidth()) / w, float(canvasH) / h); };
        compact = compactWidth && compactHeight && fit(compactWidth, compactHeight) > fit(wideWidth, wideHeight);
        width = compact ? compactWidth : wideWidth;
        height = compact ? compactHeight : wideHeight;
        const float scale = fit(width, height);
        transform = AffineTransform::scale(scale).translated(
            0.5f * (getWidth() - width * scale),
            float(chromeH) + 0.5f * (canvasH - height * scale));
        const auto viewport = Rectangle<float>(0, 0, float(width), float(height));
        const auto layout = [&](auto& group) {
            for (auto& item : group) {
                const auto shift=compact ? offsets.at(item.get()) : juce::Point<float>{};
                item->setBounds((item->bounds+shift).getIntersection(viewport).transformedBy(transform).toNearestIntEdges());
            }
        };
#ifdef MUD_CANVAS
        layout(canvases);
#endif
        layout(buttons);
        layout(targets);
        layout(labels);
    }

    void paint(Graphics& g) override {
        g.fillAll(background);
        g.reduceClipRegion(0, PresetChromeBar::heightPx, getWidth(), std::max(0, getHeight() - PresetChromeBar::heightPx));
        g.addTransform(transform);
        g.reduceClipRegion(0, 0, width, height);
        const auto* frame = currentFrame();
#ifdef MUD_CANVAS
        size_t index=0;
#endif
        for (auto& layer: layers) {
            if (compact) {
                g.saveState();
                g.addTransform(AffineTransform::translation(layer.compactOffset.x,layer.compactOffset.y));
            }
#ifdef MUD_CANVAS
            if (layer.type=="Canvas") {
                auto& canvas=canvases[index++];
                if (g.clipRegionIntersects(layer.bounds.getSmallestIntegerContainer())) canvas->render(g);
            }
            else
#endif
                layer.draw(g,source,frame,uniforms);
            if (compact) g.restoreState();
        }
    }

private:
    void repaintLayer(const SceneNode& layer) {
        const auto shift=compact ? layer.compactOffset : juce::Point<float>{};
        repaint((layer.bounds+shift).transformedBy(transform).getSmallestIntegerContainer().expanded(1));
    }
#ifdef MUD_CANVAS
    void repaintShared() {
        for (auto& canvas : canvases)
            if (!canvas->isLocal() && canvas->draws()) canvas->repaint();
        for (auto& layer : layers) if (layer.asset) repaintLayer(layer);
    }
#endif
    const AnalysisFrame* currentFrame() const {
        if (manual) return &manual->frame();
        static const AnalysisFrame empty;
        return analysis ? &analysis->frame() : &empty;
    }
    void listen(bool active) {
        if (active == visible) return;
        visible = active;
        if (!visible) {
            for (auto& target : targets) {
                target->finish();
                target->dismissEntry();
            }
#ifdef MUD_CANVAS
            for (auto& canvas:canvases) canvas->stop();
            lastTick=0;
#endif
            if (rehearsing) rehearsal.detach(*this);
            if (manual) source.spectrum.listen(false);
            manual.reset();
            analysis.reset();
            return;
        }
        if (rehearsing) rehearsal.attach(*this);
        if (needsAudio) {
            if (rehearsing) {
                manual = std::make_unique<AnalysisStream<Kernel::maxLatencySamples>>();
                manual->configure(fft, history, waveform);
                source.spectrum.listen(true);
            } else {
                analysis = std::make_unique<Analyser>(source.spectrum);
                analysis->demand(true, true, fft, history, waveform);
            }
            silent = false;
        }
        repaint();
    }

    VBlankAttachment refresh;
    double lastRefresh = -100.;
    unsigned lastNoteRevision=0;
    void timerCallback() override {
        if (!rehearsing && Time::getMillisecondCounterHiRes()-lastRefresh>45.) advanceScene();
    }
    void advanceScene([[maybe_unused]] bool runFrame = true) {
        listen(presented(*this));
        if (!visible) return;
        Values now {};
        for (size_t i = 0; i < parameterCount; ++i) if (watched[i]) now[i] = source.read(i);
        for (auto& c : targets) {
            if (previous[c->index] != now[c->index]) {
                c->repaint();
                if (auto* handler = c->getAccessibilityHandler())
                    handler->notifyAccessibilityEvent(AccessibilityEvent::valueChanged);
            }
        }
        bool changed = previous != now;
#ifdef MUD_MIDI
        const auto currentNotes=source.noteRevision.load(std::memory_order_acquire);
        changed |= std::exchange(lastNoteRevision,currentNotes)!=currentNotes;
#endif
        if (changed || source.presetRevision() != presetRevision) {
            presetRevision = source.presetRevision();
            auto label = source.presetLabel();
            if (label != lastPreset) {
                lastPreset = std::move(label);
                presetBar.setPresetLabel(lastPreset);
            }
        }
#ifdef MUD_HAS_SAMPLE
        if (tracksSample) {
            auto label=source.samples.description();
            changed |= label!=lastSample;
            lastSample=std::move(label);
        }
#endif
        if (changed) {
            for (auto& button : buttons) button->sync();
           #ifdef MUD_CANVAS
            // A callback can read any of its reflected parameter IDs.
            for (auto& canvas : canvases) if (canvas->draws()) canvas->repaint();
           #endif
        }
        bool plotsChanged = manual && manual->update(source.spectrum, rehearsalTime * 1000.);
        if (analysis && analysis->poll()) {
            const auto& frame = analysis->frame();
            const bool quiet = frame.live && frame.inputLevels.peak <= AnalysisLevels::floorDb
                                         && frame.outputLevels.peak <= AnalysisLevels::floorDb;
            plotsChanged = history || !quiet || !silent || frame.discontinuity;
            silent = quiet;
        }
#ifdef MUD_CANVAS
        const auto nowSec = Time::getMillisecondCounterHiRes()*.001;
        const double step=rehearsing ? rehearsalDelta : lastTick>0 ? std::clamp(nowSec-lastTick,0.,.1) : 0.;
        lastTick=nowSec;
        elapsedTime=rehearsing ? rehearsalTime : elapsedTime+step;
        if (runFrame) for (auto& canvas:canvases) canvas->tick(elapsedTime,step,currentFrame());
#endif
#ifdef MUD_SHADER
        // Offline rendering submits once per requested capture, even when the
        // audio and input clocks advance at a higher rate.
        if (!rehearsing) for (auto& layer : layers) {
            if (!layer.shader) continue;
            const auto size = layer.bounds.transformedBy(transform);
            if (layer.shader->tick(size.getWidth() * pixelScale, size.getHeight() * pixelScale,
                                                source.controls, *currentFrame(), -1., uniforms)) repaintLayer(layer);
        }
#endif
        // Invalidate in scene coordinates, including compact-layout offsets.
        // A shader's audio inputs never require repainting its old frame.
        if (changed || plotsChanged || taps) for (auto& layer : layers) {
            bool redraw = (layer.plot && plotsChanged);
            if (layer.index < parameterCount)
                redraw |= now[layer.index] != previous[layer.index];
            if (layer.source == "tap") {
                const float next = source.observations.read(layer.tapIndex);
                redraw |= std::exchange(layer.previousTap, next) != next;
            }
           #ifdef MUD_HAS_SAMPLE
            redraw |= changed && layer.status=="sample";
           #endif
            if (redraw) repaintLayer(layer);
        }
        previous = now;
    }

    Processor& source;
    friend class NativeRehearsal;
    NativeRehearsal rehearsal;
    const bool rehearsing = NativeRehearsal::requested();
    double rehearsalTime = 0, rehearsalDelta = 0;
    std::unique_ptr<AnalysisStream<Kernel::maxLatencySamples>> manual;
    using Analyser = NativeAnalysis<Kernel::maxLatencySamples>;
    std::unique_ptr<Analyser> analysis;
    bool needsAudio = false;
    std::array<bool, parameterCount> watched {};
    Values previous {};
#ifdef MUD_SHADER
    float pixelScale = 1.f;
    NativeScaleFactorNotifier scaleChanges {this, [this](float scale) { pixelScale = scale; }};
#endif
    bool waveform = false;
    unsigned fft = 0;
    bool visible = false, history = false, taps = false, silent = false;
    int wideWidth=0, wideHeight=0, compactWidth=0, compactHeight=0;
    bool compact=false;
    std::map<Component*,juce::Point<float>> offsets;
    int width = 0, height = 0;
    Colour background;
    AffineTransform transform;
    NativeActions actions {source};
    PresetChromeBar presetBar;
#ifdef MUD_CANVAS
    CanvasProgram program;
    bool canvasClock = false;
    std::vector<std::unique_ptr<NativeCanvas>> canvases;
    double lastTick=0, elapsedTime=0;
#endif
    std::array<float,64> uniforms {};
    std::vector<SceneNode> layers;
    std::vector<std::unique_ptr<SceneLabel>> labels;
    std::vector<std::unique_ptr<SceneButton>> buttons;
    std::vector<std::unique_ptr<SceneControl>> targets;
    JUCE_DECLARE_NON_COPYABLE_WITH_LEAK_DETECTOR(Editor)
};

} // namespace mud::host
