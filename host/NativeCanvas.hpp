#pragma once
#include <optional>
// Generated handlers run outside the audio callback. A Canvas can reuse
// editor state or request independent storage for its bound instance.
namespace mud::host {
class NativeCanvas final : public juce::Component {
public:
    Rectangle<float> bounds;
    bool dirty=false, uniformsChanged=false;
    bool followSpectrum=false, settling=false;
    std::uint64_t lastSpectrumFrame=0;
    std::function<void()> sharedRepaint;
    bool isLocal() const { return local != nullptr; }
    bool draws() const { return events.hasProperty("onDraw"); }
    void invalidate() {
        if (!dirty && !uniformsChanged) return;
        if (dirty && local) repaint();
        if ((uniformsChanged || !local) && sharedRepaint) sharedRepaint();
        dirty=uniformsChanged=false;
    }
    double x=0, y=0, down=0, wheel=0, key=0, shift=0, width, height;
#ifdef MUD_HAS_SAMPLE
    std::shared_ptr<const SampleSlot::Preview> clipView;
    unsigned clipRevision=0;
#endif
    double clipMs=0;
    double clipValue([[maybe_unused]] double position, [[maybe_unused]] int mode) const noexcept {
#ifdef MUD_HAS_SAMPLE
        if (position>=0 && position<=1 && clipView) {
            constexpr auto n=SampleSlot::Preview::bins;
            const auto i=std::min(n-1,size_t(position*n));
            if (mode==1) return clipView->high[i];
            if (mode==2) return clipView->low[i];
            if (mode==3) return clipView->rms[i];
            return std::max(clipView->high[i],-clipView->low[i]);
        }
#endif
        return 0;
    }
    double clipPeak(double x) const noexcept {return clipValue(x,0);}
    double clipMax(double x) const noexcept {return clipValue(x,1);}
    double clipMin(double x) const noexcept {return clipValue(x,2);}
    double clipRms(double x) const noexcept {return clipValue(x,3);}
    double endFrame=0, time=0, dt=0, rate=0, rms=-144, peak=-144, correlation=0;
    size_t param=parameterCount;

    NativeCanvas(Processor& p, NativeActions& a, CanvasProgram& handlers, const var& layer,
                 Rectangle<float> area, std::array<float,64>& uniforms)
        : bounds(area), width(area.getWidth()), height(area.getHeight()),
          source(p), actions(a), local(layer["state"].toString() == "local" ? std::make_unique<CanvasProgram>() : nullptr),
          program(local ? *local : handlers), custom(uniforms), events(layer) {
        initSignals(layer);
        followSpectrum = bool(layer["followSpectrum"]);
#ifdef MUD_HAS_SAMPLE
        source.samples.snapshot(clipRevision,clipView);
        clipMs=clipView->duration;
#endif
        const auto id = layer["bind"].toString();
        for (size_t i=0; i<parameterCount; ++i)
            if (id == parameters[i].id) { param=i; break; }
        if (layer.hasProperty("id")) setComponentID(layer["id"].toString());
        setTitle(layer.getProperty("label","Canvas").toString());
        bool interactive = false;
        for (auto id : {"onClick","onPointerDown","onPointerMove","onPointerUp","onDoubleClick","onKeyDown","onWheel"})
            interactive |= layer.hasProperty(id);
        setInterceptsMouseClicks(interactive,false);
        setWantsKeyboardFocus(layer.hasProperty("onKeyDown"));
        setMouseClickGrabsKeyboardFocus(layer.hasProperty("onKeyDown"));
    }
    ~NativeCanvas() override { finish(); }
    void finish() {
        down=0;
        for (size_t i=0;i<active.size();++i) if (std::exchange(active[i],false)) actions.finish(i);
    }
    void stop() { finish(); frame=nullptr; }
    void focusLost(FocusChangeType) override { finish(); }
    void mouseDown(const MouseEvent& e) override { down=1; pointer(e,"onPointerDown"); }
    void mouseDrag(const MouseEvent& e) override { pointer(e,"onPointerMove"); }
    void mouseMove(const MouseEvent& e) override { pointer(e,"onPointerMove"); }
    void mouseUp(const MouseEvent& e) override {
        const bool clicked = down && events.hasProperty("onClick") && e.mouseWasClicked()
                             && getLocalBounds().contains(e.getPosition());
        down=0; pointer(e,"onPointerUp"); finish();
        if (clicked) run("onClick");
    }
    void mouseDoubleClick(const MouseEvent& e) override { pointer(e,"onDoubleClick"); }
    void mouseWheelMove(const MouseEvent& e, const MouseWheelDetails& d) override {
        wheel=d.deltaY; pointer(e,"onWheel"); wheel=0;
    }
    bool keyPressed(const KeyPress& k) override {
        if (!events.hasProperty("onKeyDown")) return false;
        key=k.getKeyCode(); shift=k.getModifiers().isShiftDown(); run("onKeyDown"); key=0; return true;
    }
    void pointer(const MouseEvent& e,const char* name) {
        x=e.position.x*width/std::max(1,getWidth()); y=e.position.y*height/std::max(1,getHeight());
        shift=e.mods.isShiftDown(); run(name);
    }
    void run(const char* name) {
        const int handler=int(events[name]);
        if (handler) program.run(handler,*this);
        dirty |= bool(events["drawPointer"]);
        invalidate();
    }
    void tick(double t,double step,const AnalysisFrame* current) {
        time=t; dt=step; frame=current;
        endFrame=frame ? double(frame->endFrame) : 0;
#ifdef MUD_HAS_SAMPLE
        if (source.samples.snapshot(clipRevision,clipView)) clipMs=clipView->duration;
#endif
        if (frame) {
            rate=frame->rate; rms=frame->outputLevels.rms; peak=frame->outputLevels.peak;
            correlation=frame->outputLevels.correlation;
        }
        const bool newSpectrum = frame && (frame->streamRevision != segment ||
            frame->endFrame != lastSpectrumFrame || frame->live != bool(live));
        updateSignals();
        if (!followSpectrum || newSpectrum || settling) {
            if (frame) lastSpectrumFrame = frame->endFrame;
            settling = false;
            program.run(int(events["onFrame"]),*this);
        }
        if (bool(events["drawClock"])) repaint();
        invalidate();
    }
    static size_t index(double value,size_t size) {
        return value>=0 && value<double(size) ? size_t(value) : 0;
    }
    double input(double i) const {return frame ? frame->input[index(i,2049)] : -144.;}
    double output(double i) const {return frame ? frame->output[index(i,2049)] : -144.;}
    double delta(double i) const {return frame ? frame->delta[index(i,2049)] : 0.;}
    double midiNote([[maybe_unused]] double n) const noexcept {
#ifdef MUD_MIDI
        if (n>=0 && n<128 && n==std::floor(n)) return source.noteVelocity[size_t(n)].load(std::memory_order_relaxed)/127.;
#endif
        return 0.;
    }
    double get(size_t i) const { return i<parameterCount ? source.read(i) : 0.; }
    double normalized(size_t i) const { return i<parameterCount ? source.controls[i]->getValue() : 0.; }
    void uniform(double i, double v) {
        if (i>=0 && i<double(custom.size()) && std::floor(i)==i)
        {
            const float next=std::isfinite(v) && std::abs(v)<=std::numeric_limits<float>::max() ? float(v) : 0.f;
            uniformsChanged |= std::exchange(custom[size_t(i)],next)!=next;
        }
    }
    double read(double i) const {
        return i>=0 && i<double(custom.size()) && std::floor(i)==i ? custom[size_t(i)] : 0.;
    }
    void set(size_t i,double v) {
        if (i>=parameterCount || !std::isfinite(v) || (!active[i] && !actions.begin(i))) return;
        source.set(i,v);
        active[i]=down!=0;
        if (!active[i]) actions.finish(i);
    }

    #include "CanvasSignal.inc"

    void render(Graphics& g) {
        if (!events.hasProperty("onDraw")) return;
        Graphics::ScopedSaveState saved(g);
        g.addTransform(AffineTransform::translation(bounds.getX(),bounds.getY()));
        if (!g.reduceClipRegion(0,0,int(std::ceil(width)),int(std::ceil(height)))) return;
        graphics=&g; path.clear(); style={}; skipped=0;
        program.run(int(events["onDraw"]),*this);
        while (!stack.empty()) restore();
        pixels.reset();
        graphics=nullptr;
    }
    static float safe(double x) {
        return std::isfinite(x) ? float(std::clamp(x,-65536.,65536.)) : 0.f;
    }
    static float unit(double v) {return std::clamp(safe(v),0.f,1.f);}
    void save() {
        if (stack.size()>=32) { ++skipped; return; }
        stack.push_back(style);
        graphics->saveState();
    }
    void restore() {
        if (skipped) { --skipped; return; }
        if (stack.empty()) return;
        style=std::move(stack.back());
        stack.pop_back();
        graphics->restoreState();
    }
    void translate(double a,double b){if(graphics)graphics->addTransform(AffineTransform::translation(safe(a),safe(b)));}
    void scale(double a,double b){if(graphics)graphics->addTransform(AffineTransform::scale(safe(a),safe(b)));}
    void rotate(double a){if(graphics)graphics->addTransform(AffineTransform::rotation(safe(a)));}
    static Colour rgba(double r,double g,double b,double a) {
        return Colour::fromFloatRGBA(unit(r),unit(g),unit(b),unit(a));
    }
    void color(double r,double g,double b,double a) {
        style.base=rgba(r,g,b,a);
        style.stops.clear();
        style.gradient=false;
    }
    void alpha(double a) { style.opacity=unit(a); }
    void linearGradient(double x0,double y0,double x1,double y1) {
        style.from={safe(x0),safe(y0)};
        style.to={safe(x1),safe(y1)};
        style.radial=false;
        style.gradient=true;
        style.stops.clear();
    }
    void radialGradient(double cx,double cy,double r) {
        linearGradient(cx,cy,cx+std::abs(r),cy);
        style.radial=true;
    }
    void stop(double offset,double r,double g,double b,double a) {
        if (!style.gradient || style.stops.size()>=32) return;
        const auto pos=unit(offset);
        const auto next=std::upper_bound(style.stops.begin(), style.stops.end(), pos,
            [](float t, const auto& entry){return t < entry.first;});
        style.stops.insert(next, {pos,rgba(r,g,b,a)});
    }
    void shadow(double dx,double dy,double radius,double r,double g,double b,double a) {
        style.offset={safe(dx),safe(dy)};
        style.spread=std::clamp(safe(radius),0.f,64.f);
        style.shadow=rgba(r,g,b,a);
    }
    void glow(double radius,double r,double g,double b,double a) { shadow(0,0,radius,r,g,b,a); }
    void blur(double radius) {style.blur=std::clamp(safe(radius),0.f,64.f);}
    void clip() {graphics->reduceClipRegion(path);}
    void clipEvenOdd() {path.setUsingNonZeroWinding(false);clip();path.setUsingNonZeroWinding(true);}
    void fillEvenOdd() {path.setUsingNonZeroWinding(false);fill();path.setUsingNonZeroWinding(true);}
    void beginPath(){path.clear();}
    void closePath(){path.closeSubPath();}
    void moveTo(double a,double b){path.startNewSubPath(safe(a),safe(b));}
    void lineTo(double a,double b){path.lineTo(safe(a),safe(b));}
    void quadraticCurveTo(double a,double b,double u,double v){path.quadraticTo(safe(a),safe(b),safe(u),safe(v));}
    void bezierCurveTo(double a,double b,double d,double e,double u,double v){
        path.cubicTo(safe(a),safe(b),safe(d),safe(e),safe(u),safe(v));
    }
    void arc(double a,double b,double r,double start,double end){
        const auto radius=std::abs(safe(r));
        const auto first=std::remainder(safe(start),MathConstants<float>::twoPi);
        float span=std::clamp(safe(end-start),-MathConstants<float>::twoPi,MathConstants<float>::twoPi);
        if (span<0) span+=MathConstants<float>::twoPi;
        path.addCentredArc(safe(a),safe(b),radius,radius,0,first+MathConstants<float>::halfPi,
                            first+span+MathConstants<float>::halfPi,path.isEmpty());
    }
    void circle(double a,double b,double r) {
        const float radius=std::abs(safe(r));
        path.addEllipse(safe(a)-radius,safe(b)-radius,2*radius,2*radius);
    }
    void rect(double a,double b,double w,double h){path.addRectangle(safe(a),safe(b),safe(w),safe(h));}
    void roundRect(double a,double b,double w,double h,double radius) {
        path.addRoundedRectangle(safe(a),safe(b),safe(w),safe(h),std::abs(safe(radius)));
    }
    void ellipse(double a,double b,double rx,double ry) {
        const auto u=std::abs(safe(rx)), v=std::abs(safe(ry));
        path.addEllipse(safe(a)-u,safe(b)-v,2*u,2*v);
    }
    void fillRect(double a,double b,double w,double h) {
        if (!effects()) { brush(); graphics->fillRect(safe(a),safe(b),safe(w),safe(h)); return; }
        Path rectangle;
        rectangle.addRectangle(safe(a),safe(b),safe(w),safe(h));
        paintShape(rectangle);
    }
    void fill() { paintShape(path); }
    void fillUnder(double left, double right, double baseline) {
        Path area(path);
        area.lineTo(safe(right),safe(baseline));
        area.lineTo(safe(left),safe(baseline));
        area.closeSubPath();
        paintShape(area);
    }
    void stroke(double widthPx) {
        if (safe(widthPx)<=0.f) return;
        PathStrokeType pen(safe(widthPx),PathStrokeType::curved,PathStrokeType::rounded);
        if (!effects()) { brush(); graphics->strokePath(path,pen); return; }
        Path outline;
        pen.createStrokedPath(outline,path);
        paintShape(outline);
    }
    void label(const String& s,double a,double b,double size){
        if (!graphics) return;
        const auto font = Font(FontOptions(std::clamp(safe(size),1.f,1024.f)));
        if (effects()) {
            GlyphArrangement glyphs;
            glyphs.addLineOfText(font,s,safe(a),safe(b));
            Path outline;
            glyphs.createPath(outline);
            paintShape(outline);
            return;
        }
        brush();
        graphics->setFont(font);
        graphics->drawSingleLineText(s,int(safe(a)),int(safe(b)));
    }
    void text(const char* s,double a,double b,double size){label(String::fromUTF8(s),a,b,size);}
    void value(double v,double a,double b,double size){label(String(v,2),a,b,size);}

private:
    Processor& source;
    NativeActions& actions;
    std::unique_ptr<CanvasProgram> local;
    CanvasProgram& program;
    std::array<float,64>& custom;
    var events;
    std::array<bool,parameterCount> active {};
    const AnalysisFrame* frame=nullptr;
    Graphics* graphics=nullptr;
    Path path;
    struct Style {
        Colour base=Colours::white, shadow=Colours::transparentBlack;
        bool gradient=false, radial=false;
        juce::Point<float> from, to, offset;
        std::vector<std::pair<float,Colour>> stops;
        float opacity=1, spread=0, blur=0;
    };
    Style style;
    std::vector<Style> stack;
    int skipped=0;
    bool effects() const { return style.blur>0 || !style.shadow.isTransparent(); }
    void brush() {
        if (!style.gradient || style.stops.empty()) {
            graphics->setColour((style.gradient ? Colours::transparentBlack : style.base)
                                  .withMultipliedAlpha(style.opacity));
            return;
        }
        const auto& stops=style.stops;
        if (style.from==style.to || stops.size()==1) {
            graphics->setColour(stops.back().second.withMultipliedAlpha(style.opacity));
            return;
        }
        ColourGradient gradient(stops.front().second,style.from,stops.back().second,style.to,style.radial);
        for (const auto& [t,colour] : stops)
            if (t>0 && t<1) gradient.addColour(t, colour);
        gradient.multiplyOpacity(style.opacity);
        graphics->setGradientFill(gradient);
    }

    // Soften the coverage mask before applying the current paint. Downsample
    // large radii for bounded work and preserve the sharp source on glows.
    Image mask;
    void drawMask(const Path& shape, float radius, juce::Point<float> offset) {
        if (radius<=0) {
            graphics->fillPath(shape, AffineTransform::translation(offset));
            return;
        }
        const auto area=shape.getBounds().translated(offset.x,offset.y).expanded(3*radius+1)
            .getIntersection(graphics->getClipBounds().toFloat().expanded(3*radius+1));
        if (area.isEmpty()) return;
        const auto step=std::max({1.f,radius/2.f,area.getWidth()/1024.f,area.getHeight()/1024.f});
        const int w=std::max(3,int(std::ceil(area.getWidth()/step)));
        const int h=std::max(3,int(std::ceil(area.getHeight()/step)));
        if (mask.getWidth()!=w || mask.getHeight()!=h) mask=Image(Image::SingleChannel,w,h,true);
        else mask.clear(mask.getBounds());
        {
            Graphics g(mask);
            g.setColour(Colours::white);
            g.fillPath(shape, AffineTransform::translation(offset-area.getPosition()).scaled(1/step));
        }
        const float sigma=radius/step;
        mask.getPixelData()->applySingleChannelBoxBlurEffect(std::max(1,int(std::round(.75f*sigma*sigma))));
        graphics->drawImageTransformed(mask,AffineTransform::scale(step).translated(area.getPosition()),true);
    }
    void paintShape(const Path& shape) {
        if (!style.shadow.isTransparent()) {
            const float opacity=style.opacity*(style.gradient ? 1.f : style.base.getFloatAlpha());
            graphics->setColour(style.shadow.withMultipliedAlpha(opacity));
            drawMask(shape,std::hypot(style.spread,style.blur),style.offset);
        }
        brush();
        drawMask(shape,style.blur,{});
    }
};
} // namespace mud::host
