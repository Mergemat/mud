// Exercise the shipped view and native audio relay, with no extra FFT client.
// Exact-bin cosines distinguish a new interval from an old frame on resume.
namespace wave::probe {
static var inspectTrace(AudioPluginInstance& plugin) {
    auto prepare = [&](int hz) {
        plugin.releaseResources();
        plugin.prepareToPlay(hz, 128);
        plugin.reset();
    };
    auto render = [&](int bin, float amplitude) {
        Buffer b(2, 128);
        MidiBuffer midi;
        float dry[128];
        for (int n = 0; n < 4096; n+=128) {
            for (int i = 0; i < 128; ++i) {
                dry[i] = amplitude * float(std::cos(juce::MathConstants<double>::twoPi*(n+i)*bin/4096));
                b.setSample(0, i, dry[i]);
                b.setSample(1, i, -dry[i]);
            }
            plugin.processBlock(b, midi);
            for (int i = 0; i < 128; ++i)
                require(b.getSample(0,i) == dry[i] && b.getSample(1,i) == -dry[i],
                        "Trace affected the native signal");
        }
    };
    auto report = std::make_unique<DynamicObject>();
    prepare(48000);
    {
        View view(plugin, false);
        view.eval("window.readTrace = () => document.getElementById('reading').dataset; true");
        auto active = [&] {
            return view.eval("window[Symbol.for('wave.host')].spectrumActive") == "1";
        };
        auto expect = [&](int rate, int bin, float amplitude) {
            render(bin, amplitude);
            String snapshot;
            auto before = Clock::now();
            waitFor([&] {
                require(elapsed(before) < 3600, "Expected bin " + String(bin) + " at " + String(rate) + " Hz, got " + snapshot);
                snapshot = view.eval("JSON.stringify(readTrace())");
                const auto row = JSON::parse(snapshot);
                return row["bin"].toString().getIntValue() == bin
                    && row["rate"].toString().getIntValue() == rate
                    && row["valid"].toString().getIntValue() == 4096;
            });
            const auto row = JSON::parse(snapshot);
            const double db = row["db"].toString().getDoubleValue();
            const double hz = row["hz"].toString().getDoubleValue();
            require(std::abs(db - 20*std::log10(amplitude)) < .001
                && std::abs(hz - bin*rate/4096.) < .01, "Live level or frequency mismatch: " + snapshot);
            require(row["monoNull"].toString() == "true"
                    && row["correlation"].toString().getDoubleValue() < -.9999, "Missed mono null");
            require(view.eval("document.getElementById('level').textContent === (+readTrace().db).toFixed(2)+' dBFS'") == "1",
                    "Incorrect visible level");
            auto value = std::make_unique<DynamicObject>();
            value->setProperty("rate", rate);
            value->setProperty("hz", hz);
            value->setProperty("db", db);
            value->setProperty("bin", bin);
            report->setProperty("bin" + String(bin), var(value.release()));
        };
        require(active(), "Trace did not request live frames");
        expect(48000, 1536, .25f);
        view.eval("document.getElementById('hold').click();true");
        require(!active(), "Trace still demanded a full-rate feed on Hold");
        const auto held = view.eval("JSON.stringify(readTrace())");
        render(512, .5f);
        auto start = Clock::now();
        waitFor([&] { return elapsed(start) >= 140; });
        require(held == view.eval("JSON.stringify(readTrace())"), "Held cursor moved while audio ran");
        view.eval("document.getElementById('hold').click();true");
        require(active(), "Resume did not request audio");
        expect(48000, 256, .5f);
        view.eval("document.getElementById('reset').click();true");
        start = Clock::now();
        waitFor([&] {
            require(elapsed(start) < 3500, "Clear left stale data: " + view.eval("JSON.stringify(readTrace())"));
            return view.eval("Number(readTrace().count)===0 && !readTrace().end") == "1";
        });
        prepare(96000);
        expect(96000, 1664, .125f);
        prepare(192000);
        expect(192000, 1280, .25f);
        report->setProperty("hold_unsubscribed", true);
        report->setProperty("clear", true);
    }
    View reopened(plugin,false);
    // AU may reparent the same view. A retained stopped reading is useful for
    // inspection, but it must not look live or contaminate the next signal.
    auto since = Clock::now();
    waitFor([&] {
        require(elapsed(since) < 2000, "Reopened with a false live label");
        return reopened.eval("['Ready','Stopped'].includes(document.getElementById('status').textContent)") == "1";
    });
    report->setProperty("reopen_status", reopened.eval("document.getElementById('status').textContent"));
    render(384, .5f);
    since = Clock::now();
    waitFor([&] {
        require(elapsed(since) < 2500, "Failed to replace previous reading");
        return reopened.eval(R"JS((() => {
            const reading = document.getElementById('reading').dataset;
            return document.getElementById('status').textContent === 'Live'
                && +reading.bin === 384 && +reading.count === 1 && +reading.hz === 18000
                && Math.abs(+reading.db + 6.0206) < .001;
        })())JS") == "1";
    });
    report->setProperty("reopen", true);
    report->setProperty("transparent_frames", 4096*6);
    return var(report.release());
}
} // namespace wave::probe
