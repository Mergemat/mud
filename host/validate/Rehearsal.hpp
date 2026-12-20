#pragma once

// Included by Editor.mm in mud::probe. The embedded plugin owns its JUCE
// tree and software rasteriser. Exchange copied PNG bytes and JSON only.
struct OffscreenScene : HostedEditor {
    RehearsalPeer peer {};

    OffscreenScene(AudioPluginInstance& p, const var& job)
        : HostedEditor(p, job["scene"]["width"], job["scene"]["height"]) {
        until([&] { return locate(panel.contentView); },
              "No native rehearsal peer. Rebuild the plugin with the current MUD version");
        require(!findView(panel.contentView) && !panel.keyWindow && !panel.mainWindow,
                "Expected a noninteractive native scene");
    }

    bool locate(NSView* view) {
        NSData* bytes = objc_getAssociatedObject(view, RehearsalPeer::key());
        if (bytes && bytes.length == sizeof(peer)) {
            [bytes getBytes:&peer length:sizeof(peer)];
            return peer.context && peer.dispatch;
        }
        for (NSView* child in view.subviews)
            if (locate(child)) return true;
        return false;
    }

    MemoryBlock call(const var& message) {
        MemoryBlock response;
        auto receive = [](void* dest, const void* data, size_t size) {
            static_cast<MemoryBlock*>(dest)->append(data, size);
        };
        require(peer.dispatch(peer.context, json(message).toRawUTF8(), &response, receive),
                message["type"].toString() == "capture"
                    ? String("Native frame failed. Check Metal shader execution and PNG capture")
                    : "Native action refused: " + json(message).substring(0, 200));
        return response;
    }

    var state(const String& name = "state") {
        auto data = call(command(name));
        return JSON::parse(String::fromUTF8(static_cast<const char*>(data.getData()), int(data.getSize())));
    }

    static var command(const String& type) {
        var cmd(new DynamicObject());
        cmd.getDynamicObject()->setProperty("type", type);
        return cmd;
    }
};

void rehearse(AudioPluginInstance& effect, const var& job, DynamicObject& result) {
    const auto& request = job["rehearsal"];
    const int count = request["frames"], fps = request["fps"], start = request["start"], end = request["end"];
    const auto* events = request["events"].getArray();
    const auto* settings = request["settings"].getArray();
    require(events && settings && settings->size() == job["params"].size() &&
            count >= 1 && count <= 14400 && fps > 0 && fps <= 120 &&
            start >= 0 && start <= end && end <= 240 * rate, "Invalid native timeline");
    auto audio = readWav(request["input"].toString(), std::max(1, end));
    const File dir(request["dir"].toString());
    OffscreenScene scene(effect, job);
    auto resize = scene.command("resize");
    resize.getDynamicObject()->setProperty("width", request["width"]);
    resize.getDynamicObject()->setProperty("height", request["height"]);
    scene.call(resize);
    for (int i = 0; i < settings->size(); ++i) {
        auto set = scene.command("set");
        set.getDynamicObject()->setProperty("index", i);
        set.getDynamicObject()->setProperty("value", (*settings)[i]);
        scene.call(set);
    }
    MidiBuffer notes;
    Array<var> trace;
    int frame = 0, event = 0, position = 0;
    auto tick = scene.command("tick");
    for (;;) {
        @autoreleasepool {
            // No sleep or simulated transport. Each sample runs once, even
            // for a long lead-in or a gesture between two output images.
            tick.getDynamicObject()->setProperty("at", double(position) / rate);
            scene.call(tick);
            bool edited = false;
            while (event < events->size() && int((*events)[event]["sample"]) == position) {
                const auto& e = (*events)[event++];
                if (e["type"]=="note") {
                    int key=e["key"], velocity=e["velocity"];
                    require(effect.acceptsMidi() && key>=0 && key<128 && velocity>=0 && velocity<128,"Invalid MIDI action");
                    notes.addEvent(velocity ? MidiMessage::noteOn(1,key,uint8(velocity)) : MidiMessage::noteOff(1,key),0);
                } else if (e["type"] == "expect") {
                    const auto id = e["id"].toString();
                    const auto values = scene.state();
                    const double actual = values[Identifier(id)];
                    require(values.hasProperty(id) && std::abs(actual - double(e["value"])) <= double(e["tolerance"]),
                            "Expected " + id + " = " + json(e["value"]) + ", got " + json(values[Identifier(id)])
                              + " at sample " + String(position));
                } else {
                    scene.call(e);
                    edited = true;
                    // Allow JUCE's asynchronous button and text callbacks
                    // to complete before assertions at the same sample.
                    if (e["type"] == "key")
                        [[NSRunLoop currentRunLoop] runUntilDate:[NSDate dateWithTimeIntervalSinceNow:0.002]];
                }
            }
            if (edited) {
                // Refresh parameter views without a second onFrame at dt=0.
                tick.getDynamicObject()->setProperty("refresh", true);
                scene.call(tick);
                tick.getDynamicObject()->removeProperty("refresh");
            }
            auto nextFrame = [&] { return start + int((int64(frame) * rate + fps / 2) / fps); };
            if (frame < count && nextFrame() == position) {
                const String name = String(frame).paddedLeft('0', 6) + ".png";
                const auto png = scene.call(scene.command("capture"));
                require(png.getSize() && dir.getChildFile(name).replaceWithData(png.getData(), png.getSize()),
                        "Cannot save " + name);
                var row(new DynamicObject());
                row.getDynamicObject()->setProperty("sample", position);
                row.getDynamicObject()->setProperty("values", scene.state());
                trace.add(std::move(row));
                ++frame;
            }
            if (position == end) break;
            int next = std::min(end, position + rate / 60);
            if (frame < count) next = std::min(next, nextFrame());
            if (event < events->size()) next = std::min(next, int((*events)[event]["sample"]));
            require(next > position, "Invalid native event order");
            if (!notes.isEmpty()) {
                const int n=std::min(block,next-position);
                float silent[2][block]{};
                float* lanes[]={audio.getWritePointer(0,position),audio.getWritePointer(1,position),silent[0],silent[1]};
                Buffer slice(lanes,std::max(2,effect.getTotalNumInputChannels()),n);
                effect.processBlock(slice,notes);
                notes.clear();
                position+=n;
            }
            renderRange(effect, audio, position, next);
            position = next;
        }
    }
    require(frame == count && event == events->size(), "Incomplete native rehearsal");
    FileOutputStream data(dir.getChildFile("output.f32"));
    for (int ch = 0; ch < 2; ++ch) {
        auto* channel = audio.getReadPointer(ch);
        for (int i = 0; i < audio.getNumSamples(); ++i)
            require(std::isfinite(channel[i]), "Non-finite plugin output");
        require(data.write(channel, sizeof(float)*audio.getNumSamples()), "Cannot write audio");
    }
    data.flush();
    require(data.getStatus().wasOk(), "Cannot flush audio");
    result.setProperty("scene", scene.state("inspect"));
    result.setProperty("values", scene.state());
    result.setProperty("trace", std::move(trace));
    result.setProperty("events_run", event);
}
