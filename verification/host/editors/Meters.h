// Exercise the exported product through public host and editor APIs only.
// Run short sequences without pumping the GUI to force a single meter batch.
namespace wave::probe {
static var inspectMeters(AudioPluginInstance& plugin, AudioProcessorParameter& fader) {
    auto prepare = [&](int hz, int size = 128) {
        plugin.releaseResources();
        plugin.prepareToPlay(hz, size);
        plugin.reset();
    };
    auto render = [&](int n, float left, float right, float last, bool single = false) {
        Buffer b(2, n);
        for (int i = 0; i < n; ++i) {
            b.setSample(0, i, left);
            b.setSample(1, i, i == n - 1 ? last : right);
        }
        if (single) {
            MidiBuffer midi;
            plugin.processBlock(b, midi);
        } else {
            renderRange(plugin, b, 0, n);
        }
        return b.getSample(1, n - 1);
    };
    auto report = std::make_unique<DynamicObject>();
    prepare(48000);
    fader.setValueNotifyingHost(.5f);
    {
        View view(plugin, false);
        view.eval(R"JS((() => {
            const q = waveTiming;
            q.readings = [];
            q.stops = 0;
            q.listen = Wave.subscribe(s => q.readings.push({p:s.peak.slice(), t:s.scope.slice(), v:s.values.fader}));
            q.audioOff = Wave.onAudio(a => {
                if (a.stopped) ++q.stops;
                else q.last = [a.rate, a.output[1].at(-1), a.validFrames, a.discontinuity, a.endFrame];
            });
            return true;
        })())JS");
        const auto wait = [&](double ms) {
            const auto begin = Clock::now();
            waitFor([&] { return elapsed(begin) >= ms; });
        };
        wait(70); // Let the native subscription reach the processor.
        const auto clear = [&] {
            view.eval("waveTiming.last = null; waveTiming.stops = waveTiming.readings.length = 0");
        };
        const auto check = [&](int hz, float left, float right, float tail, float level, int points = 256) {
            // A control echo can publish the previous peak between clear()
            // and render(). Read the state accompanying the audio update.
            String snapshot;
            waitFor([&] {
                snapshot = view.eval("waveTiming.last ? JSON.stringify([waveTiming.last,"
                                     "waveTiming.readings.at(-1)]) : ''");
                return snapshot.isNotEmpty();
            });
            const auto payload = JSON::parse(snapshot);
            const auto& history = payload[0];
            require(int(history[0]) == hz && std::abs(float(history[1]) - right) < 1e-6f,
                    "Incorrect full-rate stereo history");
            const auto& row = payload[1];
            const auto& peak = row["p"];
            require(std::abs(float(peak[0]) - left) < 1e-6f && std::abs(float(peak[1]) - right) < 1e-6f,
                    "Editor missed a peak or displayed a stale one");
            require(std::abs(float(row["v"]) - level) < 1e-6f, "Unexpected automation value during gesture");
            const auto* trace = row["t"].getArray();
            require(trace && trace->size() == 256, "Missing meter trace");
            for (int i = 0; i < 256; ++i)
                require(std::abs(float((*trace)[i]) - (i < 256 - points ? 0.f : tail)) < 1e-6f,
                        "Incorrect or stale trace samples");
        };

        clear();
        // Sample 511 is between trace points. It must still contribute to peak.
        const auto last = render(512, .125f, -.25f, 1.75f);
        require(last == 1.75f, "Unexpected fixture output");
        check(48000, .0625f, last, -.09375f, .5f);
        report->setProperty("last_sample", last);

        view.eval("Wave.begin('fader'); Wave.set('fader', .25); true");
        waitFor([&] { return std::abs(fader.getValue() - .25f) < 1e-6f; });
        clear();
        fader.setValueNotifyingHost(.875f);
        require(render(4096, .125f, -.25f, .5f) == .875f, "Automation did not reach the kernel");
        check(48000, .109375f, .875f, -.1640625f, .25f);
        view.eval("Wave.end('fader'); true");
        waitFor([&] { return view.eval("Wave.values.fader === .875") == "1"; });
        report->setProperty("automation", true);

        clear();
        fader.setValueNotifyingHost(.5f);
        render(4096, .25f, .97f, .97f);
        prepare(192000);
        // Wait for a GUI tick with just half an analysis packet at the
        // new rate. A queued 48 kHz packet must not reach either display.
        render(128, .125f, .0625f, .0625f);
        waitFor([&] { return view.eval("waveTiming.readings.length > 0") == "1"; });
        require(view.eval("!waveTiming.last && waveTiming.readings[0].p.every(v => v === .0625)") == "1",
                "Stale meter or history after a partial rate-change block");
        clear();
        render(128, .125f, .0625f, .0625f);
        check(192000, .0625f, .0625f, .0625f, .5f, 32);
        require(view.eval("waveTiming.last[2] === 256 && waveTiming.last[3]") == "1",
                "New history did not start with a fresh packet");
        report->setProperty("rate_change", true);

        clear();
        prepare(48000, 8192);
        const auto large = render(8192, .1f, .2f, 1.9f, true);
        require(large == 1.9f, "Unexpected large-block output");
        check(48000, .05f, large, .125f, .5f);
        report->setProperty("large_block", large);
        waitFor([&] {
            return view.eval("waveTiming.stops > 0 && waveTiming.readings.at(-1).p.every(v => v === 0)") == "1";
        });

        // One 8192-frame render period spans 171 ms. A host can split it
        // around automation or into regular slices. Neither may look idle
        // after 120 ms or reset the sample clock before the next period.
        for (int period = 1; period <= 2; ++period) {
            clear();
            if (period == 1) {
                render(7681, .1f, .2f, .2f, true);
                render(511, .1f, .2f, 1.9f, true);
            } else {
                render(8192, .1f, .2f, 1.9f);
            }
            check(48000, .05f, large, .125f, .5f);
            wait(210);
            require(view.eval("!waveTiming.stops && waveTiming.readings.every(r => r.p[1] > 0)"
                              " && waveTiming.last[4] === " + String(period * 8192)) == "1",
                    "Split render caused a false idle or reset the sample clock");
        }
        // A subsequent ordinary block restores the short idle timeout.
        clear();
        render(256, .1f, .2f, .2f, true);
        waitFor([&] { return view.eval("!!waveTiming.last") == "1"; });
        wait(230);
        require(view.eval("waveTiming.last[4] === 16640 && !waveTiming.last[3] && waveTiming.stops === 1"
                          " && waveTiming.readings.at(-1).p.every(v => v === 0)") == "1",
                "Meters retained a long timeout after a short block");
        report->setProperty("split_blocks", true);

        // Reopen immediately, with a nonzero batch still queued. AU can
        // reparent the underlying editor instead of destroying it here.
        render(4096, .225f, .925f, .925f);
    }
    View reopened(plugin, false);
    require(reopened.eval(R"JS((() => {
        let silent;
        Wave.subscribe(s => silent = s.peak.every(v => v === 0) && s.scope.every(v => v === 0))();
        return silent;
    })())JS") == "1", "Reopened editor replayed old audio");
    report->setProperty("reopen_silent", true);
    return var(report.release());
}
} // namespace wave::probe
