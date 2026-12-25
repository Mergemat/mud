// Public analysis and raster operations of NativeCanvas. Only touched
// on the message thread. Each bound layer owns its display state.
double live = 0, signal = 0;
double minHz = 20, maxHz = 20000, minDb = -96, maxDb = 0;
double strokeWidth = 1, attackMs = 0, releaseMs = 0, smoothOctaves = 0;
private:
    int lane = 1, side = 0, observation = -1;
    bool singleChannel = false, usesAudio = false;
    String metric;
    Colour ink, track, base, finishColour;
    std::vector<Colour> palette;
    Image rasterImage, historyImage;
    std::optional<Image::BitmapData> pixels;
    std::uint64_t drawnHistory=0, drawnStream=0;
    double drawnRate=0;
    struct Memory { double value = 0, expiry = 0; bool ready = false; };
    std::vector<Memory> envelopes, holds;
    std::uint64_t segment = 0;

    void initSignals(const var& n) {
        usesAudio = n["usesAudio"];
        const auto inputName = n["source"].toString();
        lane = inputName == "input" ? 0 : inputName == "delta" ? 2 : 1;
        side = n["channel"].toString() == "right";
        singleChannel = n.hasProperty("channel");
        if (inputName == "tap") observation = n["tapIndex"];
        metric = n["metric"].toString();
        minHz = n.getProperty("minHz", 20.); maxHz = n.getProperty("maxHz", 20000.);
        minDb = n.getProperty("minDb", -96.); maxDb = n.getProperty("maxDb", 0.);
        strokeWidth = n.getProperty("strokeWidth", 1.);
        attackMs = n["attackMs"]; releaseMs = n["releaseMs"]; smoothOctaves = n["smoothOctaves"];
        ink = sceneColour(n["color"], Colours::white);
        track = sceneColour(n["stroke"]);
        base = sceneColour(n["fill"]);
        finishColour = sceneColour(n["endColor"], base);
    }
    void updateSignals() {
        live = frame && frame->live;
        if (usesAudio && frame && segment != frame->streamRevision) {
            segment = frame->streamRevision;
            envelopes.clear(); holds.clear();
        }
        if (observation >= 0) signal = source.observations.read(observation);
        else if (frame) {
            const auto& levels = lane == 0 ? frame->inputLevels : frame->outputLevels;
            const double peakDb = singleChannel ? (side ? levels.peakR : levels.peakL) : levels.peak;
            const double rmsDb = singleChannel ? (side ? levels.rmsR : levels.rmsL) : levels.rms;
            signal = metric == "peak" ? peakDb : metric == "peakHz" ? levels.peakHz :
                     metric == "correlation" ? levels.correlation : metric == "monoLoss" ?
                     levels.monoLoss : rmsDb;
        }
    }
    static Memory* slot(std::vector<Memory>& cells, double k) {
        if (!(k >= 0 && k < 2049)) return nullptr;
        if (cells.size() <= size_t(k)) cells.resize(size_t(k) + 1);
        return &cells[size_t(k)];
    }
public:
    double intensity(double db) const { return std::clamp((db - minDb)/(maxDb - minDb),0.,1.); }
    double frequency(double t) const { return minHz * std::pow(maxHz/minHz, std::clamp(t,0.,1.)); }
    double binHz(double bin) const { return bin * rate / AnalysisFrame::size; }
    double sample(double i) const {
        return frame ? frame->samples[(lane==0 ? 0 : 2) + side][index(i,4096)] : 0.;
    }
    double lastHz=-1, lastRate=-1;
    int lastRow=-1;
    double history(double x, double hz) {
        if (!frame || !(x>=0 && x<AnalysisFrame::columns) || !std::isfinite(hz)) return -144.;
        if (lastHz!=hz || lastRate!=frame->rate) {
            lastHz=hz; lastRate=frame->rate;
            lastRow=frame->historyRow(hz);
        }
        return frame->history(int(x),lastRow);
    }
    // Peak over all in-band bins plus linearly interpolated boundaries.
    // A delta plot selects by magnitude, retaining the sign of a reduction.
    double band(double lo, double hi) const {
        const double floor = lane == 2 ? 0. : -144.;
        if (!live || !(rate>0 && lo>=0 && hi>=lo && lo<=rate*.5)) return floor;
        const auto& bins = lane==0 ? frame->input : lane==2 ? frame->delta : frame->output;
        const double a=std::min(2048.,lo*4096./rate), b=std::min(2048.,hi*4096./rate);
        auto readAt = [&](double k) {
            const auto i = size_t(k);
            return double(bins[i]) + (k-i)*(bins[std::min(i+1,bins.size()-1)]-bins[i]);
        };
        double peakValue = readAt(a);
        auto take = [&](double v) {
            if (lane == 2 ? std::abs(v)>std::abs(peakValue) : v>peakValue) peakValue=v;
        };
        take(readAt(b));
        for (int i=int(a)+1; i<b; ++i) take(bins[size_t(i)]);
        return peakValue;
    }
    double envelope(double k, double value, double attack, double release) {
        auto* cell = slot(envelopes,k);
        if (!cell || !std::isfinite(value)) return 0.;
        const double ms = value > cell->value ? attack : release;
        const double weight = !cell->ready || !(ms > 0) ? 1. : -std::expm1(-dt*1000./ms);
        cell->value += (value-cell->value)*weight;
        if (followSpectrum) {
            if (std::abs(cell->value-value)*height < .01) cell->value = value;
            else settling = true;
        }
        cell->ready = true;
        return cell->value;
    }
    double hold(double k, double value, double ms, double decay) {
        auto* cell=slot(holds,k);
        if (!cell || !std::isfinite(value)) return 0.;
        if (!cell->ready || value>=cell->value) {
            cell->ready=true; cell->value=value; cell->expiry=time+std::max(0.,ms)*.001;
        } else if (time>cell->expiry) {
            cell->value=std::max(value,cell->value-std::min(dt,time-cell->expiry)*std::max(0.,decay));
        }
        return cell->value;
    }
    void useInk() {style.gradient=false; style.base=ink;}
    void useTrack() {style.gradient=false; style.base=track;}
    void useFill() {
        style.gradient=false; style.base=base;
        if (base!=finishColour) {
            linearGradient(0.,0.,0.,height);
            style.stops={{0.f,base},{1.f,finishColour}};
        }
    }
    // A scalar raster is a general drawing primitive. Map its normalized
    // samples through the layer's three-colour palette and composite once.
    void initPalette() {
        if (palette.empty()) {
            const auto mid = events.hasProperty("endColor") ? finishColour : base.interpolatedWith(ink,.5f);
            for (int i=0;i<256;++i) {
                const float t=i/255.f;
                palette.push_back(t<.5f ? base.interpolatedWith(mid,2*t) : mid.interpolatedWith(ink,2*t-1));
            }
        }
    }
    void waveformPath() {
        plotEnvelope(path, AnalysisFrame::size, [this](int i) {
            return juce::Point<float>(safe(i*width/(AnalysisFrame::size-1)), safe(height*unit(.5-.5*sample(i))));
        });
    }
    void drawHistory() {
        if (!frame) return;
        constexpr int w=AnalysisFrame::columns, h=AnalysisFrame::rows;
        const bool reset=historyImage.isNull() || drawnStream!=frame->streamRevision || drawnRate!=frame->rate;
        const int n=reset ? w : int(std::min<std::uint64_t>(w,frame->historyRevision-drawnHistory));
        if (n) {
            initPalette();
            if (historyImage.isNull()) historyImage=Image(Image::ARGB,w,h,false,SoftwareImageType());
            Image::BitmapData dst(historyImage,Image::BitmapData::readWrite);
            for (int y=0;y<h;++y) {
                auto* row=dst.getLinePointer(y);
                if (n<w) std::memmove(row,row+4*n,4*(w-n));
                const auto sourceRow=frame->historyRow(frequency(1.-double(y)/(h-1)));
                for (int x=w-n;x<w;++x)
                    dst.setPixelColour(x,y,palette[size_t(intensity(frame->history(x,sourceRow))*255+.5)]);
            }
            drawnStream=frame->streamRevision;
            drawnHistory=frame->historyRevision;
            drawnRate=frame->rate;
        }
        graphics->setOpacity(style.opacity);
        graphics->drawImage(historyImage,Rectangle<float>(0,0,float(width),float(height)),RectanglePlacement::stretchToFit);
    }
    void raster(double w, double h) {
        pixels.reset();
        if (!(w>=1 && h>=1 && w*h<=65536)) return;
        initPalette();
        if (rasterImage.getWidth()!=int(w) || rasterImage.getHeight()!=int(h))
            rasterImage=Image(Image::ARGB,int(w),int(h),true);
        pixels.emplace(rasterImage,Image::BitmapData::writeOnly);
        for (int i=0;i<int(h);++i) std::memset(pixels->getLinePointer(i),0,size_t(int(w))*4);
    }
    void pixel(double x, double y, double value) {
        if (pixels && x>=0 && y>=0 && x<pixels->width && y<pixels->height)
            pixels->setPixelColour(int(x),int(y),palette[size_t(unit(value)*255+.5f)]);
    }
    void blitNearest() {
        Graphics::ScopedSaveState save(*graphics);
        graphics->setImageResamplingQuality(Graphics::lowResamplingQuality);
        blit();
    }
    void blit() {
        if (!pixels) return;
        pixels.reset();
        graphics->setOpacity(style.opacity);
        graphics->drawImage(rasterImage, Rectangle<float>(0,0,float(width),float(height)),RectanglePlacement::stretchToFit);
    }
