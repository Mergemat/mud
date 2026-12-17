#pragma once
#include "NativeActions.hpp"
#ifdef MUD_CANVAS
 #include "NativeCanvas.hpp"
#endif
#include "NativeRehearsal.hpp"
#include <sstream>
#ifdef MUD_VULKAN
 #include "VulkanShader.hpp"
#elif defined(MUD_SHADER)
 #include "NativeShader.hpp"
#endif

// Included after Processor. The compiler checks the finite, ordered scene.
// Decode its geometry once. Only the message thread owns paths and images.
namespace mud::host {

static Colour sceneColour(const var& value, Colour fallback = Colours::transparentBlack) {
    if (!value.isString()) return fallback;
    const auto hex = value.toString().substring(1);
    const auto n = static_cast<uint32>(hex.getHexValue64());
    return Colour(hex.length() == 8 ? ((n >> 8) | (n << 24)) : n | 0xff000000u);
}

static String parameterUnit(size_t index) {
    const String unit(parameters[index].unit);
    return unit == "Float" || parameters[index].count ? String() : " " + unit;
}

// Transparent hit regions are independent of painting. A parameter can be
// drawn anywhere and can have more than one editing surface in a scene.
class SceneControl final : public juce::Component {
public:
    SceneControl(Processor& p, NativeActions& edits, size_t i, Rectangle<float> area)
        : index(i), bounds(area), source(p), actions(edits), param(*p.controls[i]) {
        setComponentID(parameters[i].id);
        setTitle(String::fromUTF8(parameters[i].label));
        setDescription(parameters[i].id);
        setWantsKeyboardFocus(true);
        setMouseCursor(MouseCursor::UpDownResizeCursor);
    }

    ~SceneControl() override { finish(); }
    void finish() {
        if (std::exchange(dragging, false)) actions.finish(index);
    }
    void dismissEntry() {
        if (entry) entry->setVisible(false);
    }
    void mouseDown(const MouseEvent& e) override {
        if (e.mods.isPopupMenu()) return showEntry();
        if (!e.mods.isLeftButtonDown()) return;
        if (e.getNumberOfClicks() >= 2 || e.mods.isAltDown()) {
            edit(parameters[index].initial);
            return;
        }
        // Avoid opening two simultaneous gestures on one host parameter.
        if (dragging || !actions.begin(index)) return;
        dragging = true;
        previousY = e.position.y;
        target = param.getValue();
    }
    void mouseDrag(const MouseEvent& e) override {
        if (!dragging) return;
        const float distance = e.mods.isShiftDown() ? 1800.f : 180.f;
        target = std::clamp(target + (previousY - e.position.y) / distance, 0.f, 1.f);
        previousY = e.position.y;
        moveTo(target);
    }
    void mouseUp(const MouseEvent&) override { finish(); }
    void focusLost(FocusChangeType) override { finish(); repaint(); }
    void focusGained(FocusChangeType cause) override {
        keyboardFocus = cause != focusChangedByMouseClick;
        repaint();
    }
    void paint(Graphics& g) override {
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
        const float step = p.count ? 1.f / (p.count - 1)
                                   : (key.getModifiers().isShiftDown() ? 0.001f : 0.01f);
        if (code == KeyPress::returnKey) showEntry();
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

    void moveTo(float normalized) {
        const auto value = param.convertFrom0to1(std::clamp(normalized, 0.f, 1.f));
        const auto& p = parameters[index];
        edit(p.count ? p.choices[roundToInt(value)].value : value);
    }
    void edit(double physical) {
        if (!std::isfinite(physical)) return;
        if (!dragging && !actions.begin(index)) return;
        source.set(index, physical);
        if (!dragging) actions.finish(index);
        if (auto* parent = getParentComponent()) parent->repaint();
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
            return {{spec.minimum, spec.maximum}, (double(spec.maximum) - spec.minimum) / 100.};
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
        return std::make_unique<AccessibilityHandler>(*this, AccessibilityRole::slider,
            AccessibilityActions{}, AccessibilityHandler::Interfaces{std::make_unique<AccessibleValue>(*this)});
    }

    Processor& source;
    NativeActions& actions;
    RangedAudioParameter& param;
    std::unique_ptr<TextEditor> entry;
    float previousY = 0, target = 0;
    bool dragging = false, keyboardFocus = false;
};

class SceneButton final : public Button {
public:
    SceneButton(NativeActions& edits, const String& action, Rectangle<float> area)
        : Button(action), bounds(area) {
        setComponentID(action);
        setTitle(action == "saveA" ? "Save A" : action == "saveB" ? "Save B" :
                 action == "recallA" ? "Recall A" : action == "recallB" ? "Recall B" :
                 action == "undo" ? "Undo" : "Redo");
        onClick = [this, &edits, action] {
            edits.perform(action);
            if (auto* parent = getParentComponent()) parent->repaint();
        };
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
};

struct SceneNode {
    explicit SceneNode(const var& n)
        : type(n["type"].toString()), bounds(float(n["x"]), float(n["y"]), float(n["width"]), float(n["height"])),
          fill(sceneColour(n["fill"])), end(sceneColour(n["endColor"], fill)),
          ink(sceneColour(n["color"], Colours::white)), stroke(sceneColour(n["stroke"])),
          thickness(n.getProperty("strokeWidth", type == "Dial" ? 3.f : 1.f)),
          source(n["source"].toString()), metric(n["metric"].toString()),
          channel(n["channel"].toString()), text(n["text"].toString()),
          decimals(n.getProperty("decimals", 1)), tapIndex(n["tapIndex"]),
          low(n.getProperty("minDb", -96)), high(n.getProperty("maxDb", 0)),
          fromHz(n.getProperty("minHz", 20)), toHz(n.getProperty("maxHz", 20000)) {
        const auto id = n["bind"].toString();
        for (size_t i = 0; i < parameterCount; ++i)
            if (id == parameters[i].id) { index = i; break; }

        if (type == "Box") {
            const float radius = n["radius"];
            if (radius > 0) shape.addRoundedRectangle(bounds, radius);
            else shape.addRectangle(bounds);
        } else if (type == "Ellipse") {
            shape.addEllipse(bounds);
        } else if (type == "Path") {
            shape = Drawable::parseSVGPath(n["d"].toString());
            shape.applyTransform(AffineTransform::translation(bounds.getX(), bounds.getY()));
        } else if (type == "Dial") {
            radius = 0.5f * std::min(bounds.getWidth(), bounds.getHeight());
            shape.addEllipse(bounds.withSizeKeepingCentre(2*radius, 2*radius));
            radius = std::max(0.f, radius - 0.5f * thickness);
            arc(track, sweep);
        } else if (type == "Spectrogram") {
            if (!n.hasProperty("endColor")) end = fill.interpolatedWith(ink, 0.5f);
        } else if (type == "Shader") {
#ifdef MUD_VULKAN
            shader = std::make_unique<NativeShader>(n["spirv"].toString());
#elif defined(MUD_SHADER)
            shader = std::make_unique<NativeShader>(source);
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

    void arc(Path& path, float angle) const {
        path.addCentredArc(bounds.getCentreX(), bounds.getCentreY(), radius, radius, 0, -sweep, angle, true);
    }

    void drawShape(Graphics& g, Processor& processor) const {
        if (!fill.isTransparent() || !end.isTransparent()) {
            if (fill == end) g.setColour(fill);
            else g.setGradientFill(ColourGradient(fill, 0, bounds.getY(), end, 0, bounds.getBottom(), false));
            g.fillPath(shape);
        }
        const PathStrokeType pen(thickness, PathStrokeType::curved, PathStrokeType::rounded);
        if (!stroke.isTransparent() && thickness > 0) {
            g.setColour(stroke);
            g.strokePath(type == "Dial" ? track : shape, pen);
        }
        if (type == "Dial" && radius > 0 && thickness > 0) {
            g.setColour(ink);
            const float angle = (2 * processor.controls[index]->getValue() - 1) * sweep;
            Path progress;
            if (angle > -sweep) arc(progress, angle);
            progress.startNewSubPath(bounds.getCentre());
            progress.lineTo(bounds.getCentre().getPointOnCircumference(radius * 0.8f, angle));
            g.strokePath(progress, pen);
        }
    }

    String label(Processor& processor, const AnalysisFrame* frame) const {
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

    float intensity(float db) const { return float(std::clamp((db - low) / (high - low), 0., 1.)); }

    // Render every bin at its own frequency. Include fractional edge bins
    // so that a narrow selected band also spans the available width.
    void spectrum(Graphics& g, const AnalysisFrame& f) const {
        if (!f.live || f.rate <= 0) return;
        const auto& bins = source == "input" ? f.input : source == "delta" ? f.delta : f.output;
        const double step = f.rate / AnalysisFrame::size;
        const double first = fromHz / step, last = std::min(toHz / step, double(bins.size() - 1));
        if (first >= last) return;
        const double scale = bounds.getWidth() / std::log(toHz / fromHz);
        Path path;
        path.preallocateSpace(3 * (int(last - first) + 3));
        auto point = [&](double bin) {
            const int i = int(bin);
            const auto db = jmap(float(bin - i), bins[i], bins[std::min(i + 1, int(bins.size()) - 1)]);
            return juce::Point<float>(bounds.getX() + float(scale * std::log(bin / first)),
                                bounds.getBottom() - bounds.getHeight() * intensity(db));
        };
        path.startNewSubPath(point(first));
        for (int i = int(first) + 1; i < last; ++i) path.lineTo(point(i));
        path.lineTo(point(last));
        if (!fill.isTransparent()) {
            Path area(path);
            area.lineTo(point(last).x, bounds.getBottom());
            area.lineTo(bounds.getBottomLeft());
            area.closeSubPath();
            g.setColour(fill);
            g.fillPath(area);
        }
        g.setColour(ink);
        if (thickness > 0) g.strokePath(path, PathStrokeType(thickness, PathStrokeType::curved));
    }

    void waveform(Graphics& g, const AnalysisFrame& f) const {
        const auto& samples = f.samples[(source == "input" ? 0 : 2) + (channel == "right" ? 1 : 0)];
        const auto point = [&](int i) {
            return juce::Point<float>(bounds.getX() + i * bounds.getWidth() / (samples.size() - 1),
                                bounds.getCentreY() - 0.5f * bounds.getHeight() * std::clamp(samples[i], -1.f, 1.f));
        };
        Path path;
        path.preallocateSpace(3 * int(samples.size()));
        path.startNewSubPath(point(0));
        for (int i = 1; i < int(samples.size()); ++i) path.lineTo(point(i));
        g.setColour(ink);
        if (thickness > 0) g.strokePath(path, PathStrokeType(thickness, PathStrokeType::curved));
    }

    void spectrogram(Graphics& g, const AnalysisFrame& f) {
        constexpr int w = AnalysisFrame::columns, h = AnalysisFrame::rows;
        if (bitmap.isNull() || revision != f.historyRevision) {
            revision = f.historyRevision;
            if (bitmap.isNull()) bitmap = Image(Image::ARGB, w, h, false, SoftwareImageType());
            Image::BitmapData pixels(bitmap, Image::BitmapData::writeOnly);
            for (int y = 0; y < h; ++y) {
                const double hz = fromHz * std::pow(toHz / fromHz, double(y) / (h - 1));
                const int row = f.historyRow(hz);
                for (int x = 0; x < w; ++x) {
                    const float v = intensity(f.history(x, row));
                    pixels.setPixelColour(x, h - 1 - y, v < 0.5f ? fill.interpolatedWith(end, 2*v)
                                                                   : end.interpolatedWith(ink, 2*v - 1));
                }
            }
        }
        g.setOpacity(1.f);
        g.drawImage(bitmap, bounds);
    }

    void draw(Graphics& g, Processor& processor, const AnalysisFrame* frame) {
        if (type != "Path" && !g.clipRegionIntersects(bounds.expanded(thickness).getSmallestIntegerContainer()))
            return;
        if (type == "Text" || type == "Readout" || type == "Value") {
            g.setFont(font);
            g.setColour(ink);
            g.drawText(label(processor, frame), bounds, justification, false);
        } else if (type == "Shader") {
            g.setColour(fill);
            g.fillRect(bounds);
#ifdef MUD_SHADER
            shader->draw(g, bounds);
#endif
        } else if (type == "Spectrum" || type == "Waveform") {
            Graphics::ScopedSaveState save(g);
            g.reduceClipRegion(bounds.getSmallestIntegerContainer());
            if (!frame) return;
            if (type == "Spectrum") spectrum(g, *frame);
            else waveform(g, *frame);
        } else if (type == "Spectrogram") {
            if (frame) spectrogram(g, *frame);
        } else if (type != "Drag" && type != "Action") drawShape(g, processor);
    }

    static constexpr float sweep = 0.75f * MathConstants<float>::pi;
    String type;
    Rectangle<float> bounds;
    Colour fill, end, ink, stroke;
    float thickness, radius = 0;
    String source, metric, channel, text, suffix;
    int decimals, tapIndex;
    float previousTap = 0;
    double low, high;
    double fromHz, toHz;
    size_t index = parameterCount;
    Path shape, track;
    Font font { FontOptions(16.f) };
    Justification justification { Justification::centredLeft };
    Image bitmap;
#ifdef MUD_SHADER
    std::unique_ptr<NativeShader> shader;
#endif
    std::uint64_t revision = 0;
};

// Non-interactive text remains available to VoiceOver in a meter-only
// editor. Read the current value on demand, without speaking every frame.
class SceneLabel final : public juce::Component {
public:
    SceneLabel(const SceneNode& layer, std::function<String()> read)
        : bounds(layer.bounds), value(std::move(read)) {
        setInterceptsMouseClicks(false, false);
        if (layer.type == "Value") setTitle(String::fromUTF8(parameters[layer.index].label));
        if (layer.type == "Readout") setTitle((layer.source + " " + layer.channel).trim() + " " + layer.metric);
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

class Editor final : public AudioProcessorEditor, private Timer {
public:
    explicit Editor(Processor& p) : AudioProcessorEditor(p), source(p) {
        const auto scene = JSON::parse(String::fromUTF8(editorScene));
        setComponentID("mud-native");
        setTitle(p.getName());
        setFocusContainerType(FocusContainerType::keyboardFocusContainer);
        width = scene["width"];
        height = scene["height"];
        background = sceneColour(scene["background"], Colours::black);
        setOpaque(background.isOpaque());
        if (auto* nodes = scene["nodes"].getArray()) {
            layers.reserve(size_t(nodes->size()));
            for (const auto& n : *nodes) {
                auto& node = layers.emplace_back(n);
#ifdef MUD_CANVAS
                if (node.type=="Canvas") {
                    auto canvas = std::make_unique<NativeCanvas>(source, actions, program, n, node.bounds);
                    addAndMakeVisible(*canvas);
                    canvases.push_back(std::move(canvas));
                    if (bool(scene["canvasAudio"])) plotBounds = plotBounds.getUnion(node.bounds);
                    fft |= bool(scene["canvasFFT"]);
                    continue;
                }
#endif
                if (node.type == "Drag" || node.type == "Dial") {
                    auto control = std::make_unique<SceneControl>(source, actions, node.index, node.bounds);
                    addAndMakeVisible(*control);
                    targets.push_back(std::move(control));
                } else if (node.type == "Action") {
                    if (buttons.empty()) actions.enableHistory();
                    auto button = std::make_unique<SceneButton>(actions, n["action"].toString(), node.bounds);
                    addAndMakeVisible(*button);
                    buttons.push_back(std::move(button));
                } else if (node.type == "Text" || node.type == "Value" || node.type == "Readout") {
                    // layers is reserved for the entire scene before any references escape.
                    auto label = std::make_unique<SceneLabel>(node, [this, &node] {
                        return node.label(source, currentFrame());
                    });
                    addAndMakeVisible(*label);
                    labels.push_back(std::move(label));
                }
                if (node.index < parameterCount) watched[node.index] = true;
                history |= node.type == "Spectrogram";
                fft |= node.type == "Spectrum" || node.metric == "peakHz" || node.type == "Shader";
                taps |= node.source == "tap";
                if (node.type == "Waveform" || node.type == "Spectrogram" || node.type == "Spectrum"
                    || node.type == "Shader" || (node.type == "Readout" && node.source != "tap"))
                    plotBounds = plotBounds.getUnion(node.bounds);
            }
        }
        setResizable(true, false);
        setResizeLimits(std::max(1, width / 2), std::max(1, height / 2), 3 * width, 3 * height);
        setSize(width, height);
#ifdef MUD_CANVAS
        if (!canvases.empty()) startTimerHz(60);
        else
#endif
        if (taps || !plotBounds.isEmpty() || std::any_of(watched.begin(), watched.end(), [](bool b) { return b; }))
            startTimer(34);
    }

    ~Editor() override {
        stopTimer();
        listen(false);
    }
    void visibilityChanged() override { listen(presented(*this)); }
    void parentHierarchyChanged() override { visibilityChanged(); }

    int getControlParameterIndex(juce::Component& control) override {
        if (auto* target = dynamic_cast<SceneControl*>(&control)) return int(target->index);
        return -1;
    }

    void resized() override {
        const float scale = std::min(float(getWidth()) / width, float(getHeight()) / height);
        transform = AffineTransform::scale(scale).translated(0.5f * (getWidth() - width * scale),
                                                            0.5f * (getHeight() - height * scale));
        const auto viewport = Rectangle<float>(0, 0, float(width), float(height));
        const auto layout = [&](auto& group) {
            for (auto& item : group)
                item->setBounds(item->bounds.getIntersection(viewport).transformedBy(transform).toNearestIntEdges());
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
        g.addTransform(transform);
        g.reduceClipRegion(0, 0, width, height);
        const auto* frame = currentFrame();
#ifdef MUD_CANVAS
        size_t index=0;
        for (auto& layer: layers) {
            if (layer.type=="Canvas") canvases[index++]->render(g);
            else layer.draw(g,source,frame);
        }
#else
        for (auto& layer : layers) layer.draw(g, source, frame);
#endif
    }

private:
    const AnalysisFrame* currentFrame() const {
        if (manual) return &manual->frame();
        return analysis ? &analysis->frame() : nullptr;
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
        if (!plotBounds.isEmpty()) {
            if (rehearsing) {
                manual = std::make_unique<AnalysisStream<Kernel::latencySamples>>();
                manual->configure(fft, history);
                source.spectrum.listen(true);
            } else {
                analysis = std::make_unique<Analyser>(source.spectrum);
                analysis->demand(true, true, fft, history);
            }
            silent = false;
            for (auto& layer : layers) layer.bitmap = {};
        }
        repaint();
    }

    void timerCallback() override {
        if (!rehearsing) advanceScene();
    }
    void advanceScene([[maybe_unused]] bool runFrame = true) {
        listen(presented(*this));
        if (!visible) return;
        Values now {};
        for (size_t i = 0; i < parameterCount; ++i) if (watched[i]) now[i] = source.read(i);
        for (auto& c : targets) {
            if (previous[c->index] != now[c->index])
                if (auto* handler = c->getAccessibilityHandler())
                    handler->notifyAccessibilityEvent(AccessibilityEvent::valueChanged);
        }
        bool changed = previous != now;
        bool plotsChanged = manual && manual->update(source.spectrum, rehearsalTime * 1000.);
        if (analysis && analysis->poll()) {
            const auto& frame = analysis->frame();
            const bool quiet = frame.live && frame.inputLevels.peak <= AnalysisLevels::floorDb
                                         && frame.outputLevels.peak <= AnalysisLevels::floorDb;
            plotsChanged = history || !quiet || !silent || frame.discontinuity;
            silent = quiet;
        }
#ifdef MUD_SHADER
        // Offline rendering submits once per requested capture, even when the
        // audio and input clocks advance at a higher rate.
        if (!rehearsing) for (auto& layer : layers) {
            if (!layer.shader) continue;
            const auto size = layer.bounds.transformedBy(transform);
            plotsChanged |= layer.shader->tick(size.getWidth(), size.getHeight(), source.controls, *currentFrame());
        }
#endif
#ifdef MUD_CANVAS
        const auto nowSec = Time::getMillisecondCounterHiRes()*.001;
        const double step=rehearsing ? rehearsalDelta : lastTick>0 ? std::clamp(nowSec-lastTick,0.,.1) : 0.;
        lastTick=nowSec;
        elapsedTime=rehearsing ? rehearsalTime : elapsedTime+step;
        if (runFrame) for (auto& canvas:canvases) canvas->tick(elapsedTime,step,currentFrame());
        changed |= !canvases.empty();
#endif
        if (taps) for (auto& layer : layers) {
            if (layer.source == "tap") {
                const float next = source.observations.read(layer.tapIndex);
                changed |= std::exchange(layer.previousTap, next) != next;
            }
        }
        if (changed) repaint();
        else if (plotsChanged) repaint(plotBounds.transformedBy(transform).getSmallestIntegerContainer().expanded(1));
        previous = now;
    }

    Processor& source;
    friend class NativeRehearsal;
    NativeRehearsal rehearsal;
    const bool rehearsing = NativeRehearsal::requested();
    double rehearsalTime = 0, rehearsalDelta = 0;
    std::unique_ptr<AnalysisStream<Kernel::latencySamples>> manual;
    using Analyser = NativeAnalysis<Kernel::latencySamples>;
    std::unique_ptr<Analyser> analysis;
    Rectangle<float> plotBounds;
    std::array<bool, parameterCount> watched {};
    Values previous {};
    bool visible = false, history = false, fft = false, taps = false, silent = false;
    int width = 0, height = 0;
    Colour background;
    AffineTransform transform;
    NativeActions actions {source};
#ifdef MUD_CANVAS
    CanvasProgram program;
    std::vector<std::unique_ptr<NativeCanvas>> canvases;
    double lastTick=0, elapsedTime=0;
#endif
    std::vector<SceneNode> layers;
    std::vector<std::unique_ptr<SceneLabel>> labels;
    std::vector<std::unique_ptr<SceneButton>> buttons;
    std::vector<std::unique_ptr<SceneControl>> targets;
    JUCE_DECLARE_NON_COPYABLE_WITH_LEAK_DETECTOR(Editor)
};

} // namespace mud::host
