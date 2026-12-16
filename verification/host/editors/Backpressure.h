// Included after the paced worker and sample-accurate history verifier.
// These probes intentionally block the embedded JS listener, never the
// host's message loop or the worker that supplies stereo audio.
static void transportChecks(View& view, AudioPluginInstance& plugin,
                            AudioProcessorParameter& param, const Buffer& dry) {
    auto wait = [](double ms) {
        const auto start = Clock::now();
        waitFor([&] { return elapsed(start) >= ms; });
    };
    auto render = [&] {
        plugin.reset();
        Buffer packet(dry);
        renderRange(plugin, packet, 0, 8192);
    };
    view.eval("waveTiming.audio = []; waveTiming.maxPeak = 0");
    view.show(false);
    wait(130);
    render();
    wait(105);
    view.show(true);
    wait(105);
    require(view.eval("!waveTiming.audio.length && !waveTiming.maxPeak") == "1",
            "Explicitly hidden editor received or replayed meters");

    render();
    waitFor([&] { return view.eval("waveTiming.audio.length > 0") == "1"; });
    require(view.eval("waveTiming.audio[0].discontinuity && waveTiming.audio[0].endFrame === "
                      + String(8192 - plugin.getLatencySamples())) == "1",
            "Reopened history did not start a new latency-aligned stream");
    view.reload();
    view.eval(R"JS((() => {
        window.afterReload = 0;
        Wave.subscribe(s => { if (s.peak[0] > 0) ++afterReload; });
        return true;
    })())JS");
    wait(100);
    render();
    waitFor([&] { return view.eval("afterReload > 0") == "1"; });
    // Signal the host as the listener enters, then keep the evaluation
    // pending while the editor closes. Lumen maps 15 dB to 0.625.
    view.eval(R"JS((() => {
        const off = Wave.onAudio(a => {
            if (a.stopped) return;
            off();
            Wave.set("depth", 15);
            const started = performance.now();
            while (performance.now() - started < 300) {}
        });
        return true;
    })())JS");
    wait(100);
    const auto start = Clock::now();
    render();
    waitFor([&] { return std::abs(param.getValue() - .625f) < 1e-6f; });
    require(elapsed(start) < 300, "Missed the in-flight close during a busy listener");
}

static var pressure(AudioPluginInstance& plugin, AudioProcessorParameter& param, const String& mode) {
    const bool stall = mode == "stalled";
    const int hz = mode == "high_rate" ? 192000 : 48000;
    const int work = stall ? 330 : mode == "slow" ? 65 : mode == "high_rate" ? 36 : 0;
    plugin.releaseResources();
    plugin.prepareToPlay(hz, block);
    plugin.reset();
    checkBypass(plugin, true, true);
    const int delay = plugin.getLatencySamples();
    // The transient falls inside the single stall, between meter updates.
    auto dry = signal(hz, hz);
    dry.setSample(1, hz / 5 + 1, 1.75f);
    Buffer audio(dry);
    var data(new DynamicObject());
    auto& row = *data.getDynamicObject();
    {
        View view(plugin, true);
        view.eval("waveTiming.work = " + String(work) + "; waveTiming.once = " + String(int(stall)));
        view.eval(R"JS((() => {
            const q = waveTiming;
            q.maxPeak = q.stopCount = q.lastPeak = q.idle = 0;
            q.origin = performance.now();
            Wave.subscribe(s => {
                q.depth = s.values.depth;
                if (s.peak[1] > 0) q.lastPeak = performance.now() - q.origin;
                q.maxPeak = Math.max(q.maxPeak, s.peak[1]);
            });
            Wave.onAudio(a => {
                if (a.stopped) {
                    q.idle = performance.now() - q.origin;
                    ++q.stopCount;
                } else if (q.work) {
                    const start = performance.now();
                    while (performance.now() - start < q.work) {}
                    if (q.once) q.work = 0;
                }
            });
            return true;
        })())JS");
        const auto origin = Clock::now();
        pace(&plugin, audio, hz, false, row, &param);
        const double duration = elapsed(origin);
        const auto end = Clock::now();
        waitFor([&] { return elapsed(end) >= 380; });
        const auto state = JSON::parse(view.eval(R"JS((() => {
            const { maxPeak, lastPeak, idle, stopCount, depth } = waveTiming;
            return JSON.stringify({ maxPeak, lastPeak, idle, stopCount, depth });
        })())JS"));
        const double last = double(state["lastPeak"]) - duration;
        const double idle = double(state["idle"]) - duration;
        require(double(state["maxPeak"]) == 1.75, "Backpressure swallowed a single-sample peak");
        require(double(state["depth"]) == 18.0, "Automation was lost behind the busy listener");
        require(int(state["stopCount"]) == 1, "Expected one idle notification");
        require(last < 300 && idle < 380, "Browser kept replaying stale audio after stop");
        require(int(data["alloc"]) == 0, "C++ callback allocation under backpressure");
        for (int ch = 0; ch < 2; ++ch)
            for (int i = 0; i < hz; ++i)
                require(audio.getSample(ch, i) == (i < delay ? 0.f : dry.getSample(ch, i - delay)),
                        "Slow listener changed the bypass output");
        history(view, dry, audio, hz, delay, row);
        require(int(data["resets"]) == 0, "Backpressure reset the sample clock");
        if (stall || hz == 192000)
            require(int(data["gaps"]) > 0, "Expected a reported gap after an overloaded listener");
        row.setProperty("hz", hz);
        row.setProperty("work_ms", work);
        row.setProperty("last_peak_ms", roundToInt(last));
        row.setProperty("idle_ms", roundToInt(idle));
        if (stall) transportChecks(view, plugin, param, dry);
    }
    if (stall) {
        View reopened(plugin, false);
        waitFor([&] { return reopened.eval("Wave.values.depth === 15") == "1"; });
        row.setProperty("reopened", true);
    }
    checkBypass(plugin, false, true);
    return data;
}
