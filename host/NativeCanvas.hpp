#pragma once
// Generated handlers are ordinary member functions. One program instance per
// editor. Input and frame updates run on the message thread, outside paint.
namespace mud::host {
class NativeCanvas final : public juce::Component {
public:
    Rectangle<float> bounds;
    double x=0, y=0, down=0, wheel=0, key=0, shift=0, width, height;
    double time=0, dt=0, rate=0, rms=-144, peak=-144, correlation=0;

    NativeCanvas(Processor& p, NativeActions& a, CanvasProgram& handlers, const var& layer,
                 Rectangle<float> area)
        : bounds(area), width(area.getWidth()), height(area.getHeight()),
          source(p), actions(a), program(handlers), events(layer) {
        if (layer.hasProperty("id")) setComponentID(layer["id"].toString());
        setTitle(layer.getProperty("label","Canvas").toString());
        bool interactive = false;
        for (auto id : {"onPointerDown","onPointerMove","onPointerUp","onDoubleClick","onKeyDown","onWheel"})
            interactive |= layer.hasProperty(id);
        setInterceptsMouseClicks(interactive,false);
        setWantsKeyboardFocus(interactive);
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
    void mouseUp(const MouseEvent& e) override { down=0; pointer(e,"onPointerUp"); finish(); }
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
        if (!handler) return;
        program.run(handler,*this);
        if (auto* parent=getParentComponent()) parent->repaint();
    }
    void tick(double t,double step,const AnalysisFrame* current) {
        time=t; dt=step; frame=current;
        if (frame) {
            rate=frame->rate; rms=frame->outputLevels.rms; peak=frame->outputLevels.peak;
            correlation=frame->outputLevels.correlation;
        }
        program.run(int(events["onFrame"]),*this);
    }
    static size_t index(double value,size_t size) {
        return value>=0 && value<double(size) ? size_t(value) : 0;
    }
    double input(double i) const {return frame ? frame->input[index(i,2049)] : -144.;}
    double output(double i) const {return frame ? frame->output[index(i,2049)] : -144.;}
    double delta(double i) const {return frame ? frame->delta[index(i,2049)] : 0.;}
    double wave(double i) const {return frame ? frame->samples[2][index(i,4096)] : 0.;}
    double get(size_t i) const {return source.read(i);}
    void set(size_t i,double v) {
        if (!std::isfinite(v) || (!active[i] && !actions.begin(i))) return;
        source.set(i,v);
        active[i]=down!=0;
        if (!active[i]) actions.finish(i);
    }

    void render(Graphics& g) {
        Graphics::ScopedSaveState saved(g);
        g.addTransform(AffineTransform::translation(bounds.getX(),bounds.getY()));
        g.reduceClipRegion(0,0,int(std::ceil(width)),int(std::ceil(height)));
        g.setColour(Colours::white);
        graphics=&g; path.clear(); depth=skipped=0;
        program.run(int(events["onDraw"]),*this);
        while (depth>0) restore();
        graphics=nullptr;
    }
    static float safe(double x) {
        return std::isfinite(x) ? float(std::clamp(x,-65536.,65536.)) : 0.f;
    }
    static float unit(double v) {return std::clamp(safe(v),0.f,1.f);}
    void save() {if (!graphics) return; if (depth<32) { graphics->saveState();++depth; } else ++skipped;}
    void restore() {if (skipped) {--skipped;return;} if (graphics && depth>0) {graphics->restoreState();--depth;}}
    void translate(double a,double b){if(graphics)graphics->addTransform(AffineTransform::translation(safe(a),safe(b)));}
    void scale(double a,double b){if(graphics)graphics->addTransform(AffineTransform::scale(safe(a),safe(b)));}
    void rotate(double a){if(graphics)graphics->addTransform(AffineTransform::rotation(safe(a)));}
    void color(double r,double g,double b,double a) {
        if(graphics)graphics->setColour(Colour::fromFloatRGBA(unit(r),unit(g),unit(b),unit(a)));
    }
    void alpha(double a){if(graphics)graphics->setOpacity(unit(a));}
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
    void fillRect(double a,double b,double w,double h){if(graphics)graphics->fillRect(safe(a),safe(b),safe(w),safe(h));}
    void fill(){if (graphics) graphics->fillPath(path);}
    void stroke(double widthPx){if (graphics && widthPx>0) graphics->strokePath(path,PathStrokeType(safe(widthPx),PathStrokeType::curved));}
    void label(const String& s,double a,double b,double size){
        if (!graphics) return;
        graphics->setFont(Font(FontOptions(std::clamp(safe(size),1.f,1024.f))));
        graphics->drawSingleLineText(s,int(safe(a)),int(safe(b)));
    }
    void text(const char* s,double a,double b,double size){label(String::fromUTF8(s),a,b,size);}
    void value(double v,double a,double b,double size){label(String(v,2),a,b,size);}

private:
    Processor& source;
    NativeActions& actions;
    CanvasProgram& program;
    var events;
    std::array<bool,parameterCount> active {};
    const AnalysisFrame* frame=nullptr;
    Graphics* graphics=nullptr;
    Path path;
    int depth=0, skipped=0;
};
} // namespace mud::host
