#pragma once

namespace mud::host {

// Message-thread controller. Host automation and state recall never enter
// the undo stack. Each entry affects only parameters changed by that edit.
class NativeActions final {
public:
    explicit NativeActions(Processor& p) : source(p) {}

    void enableHistory() {
        if (enabled) return;
        enabled = true;
        for (size_t i = 0; i < parameterCount; ++i) order[i] = i;
        std::sort(order.begin(), order.end(), [](size_t a, size_t b) {
            return std::strcmp(parameters[a].id, parameters[b].id) < 0;
        });
        for (size_t i = 0; i < parameterCount; ++i) {
            position[order[i]] = int(i);
            ids.add(parameters[order[i]].id);
        }
    }

    // Apply a full parameter snapshot (e.g. preset load/paste/init) with proper
    // host gestures and a single atomic undo step when history is enabled.
    void applyValuesAtomic(const Values& next) {
        Array<var> inverse;
        std::array<bool, parameterCount> changed {};
        for (size_t i = 0; i < parameterCount; ++i) {
            const auto current = source.read(i);
            const auto& p = parameters[i];
            const bool differs = p.count > 0 ? (p.index(current) != p.index(next[i])) : (current != next[i]);
            if (!differs) continue;
            changed[i] = true;
            if (enabled) {
                inverse.add(position[i]);
                inverse.add(current);
            }
        }
        {
            const Processor::Batch transaction(source);
            for (size_t i = 0; i < parameterCount; ++i) {
                if (!changed[i]) continue;
                source.controls[i]->beginChangeGesture();
                source.set(i, next[i]);
                source.controls[i]->endChangeGesture();
            }
        }
        if (enabled && !inverse.isEmpty()) {
            sync();
            remember(std::move(inverse));
            persist();
        }
    }

    // An XY drag opens both gestures together and produces one undo step.
    bool begin(size_t index, size_t paired = parameterCount) {
        if (active[index] || (paired < parameterCount && (active[paired] || paired == index))) return false;
        for (const auto i : {index, paired}) {
            if (i == parameterCount) continue;
            active[i] = true;
            before[i] = source.read(i);
            versions[i] = source.restores.load();
            source.controls[i]->beginChangeGesture();
        }
        return true;
    }

    void finish(size_t index, size_t paired = parameterCount) {
        Array<var> patch;
        for (const auto i : {index, paired}) {
            if (i == parameterCount || !std::exchange(active[i], false)) continue;
            source.controls[i]->endChangeGesture();
            if (!enabled || versions[i] != source.restores.load() || source.read(i) == before[i]) continue;
            patch.add(position[i]);
            patch.add(before[i]);
        }
        if (patch.isEmpty()) return;
        sync();
        remember(std::move(patch));
        persist();
    }

    void perform(const String& action) {
        if (!enabled || std::any_of(active.begin(), active.end(), [](bool a) { return a; })) return;
        sync();
        if (action == "saveA" || action == "saveB") {
            Array<var> values;
            for (size_t i = 0; i < parameterCount; ++i) {
                values.add(int(i));
                values.add(source.read(order[i]));
            }
            (action == "saveA" ? a : b) = std::move(values);
        } else if (action == "recallA" || action == "recallB") {
            auto inverse = apply(action == "recallA" ? a : b);
            if (!inverse.size()) return;
            remember(std::move(inverse));
        } else {
            auto& from = action == "undo" ? undo : redo;
            auto& to = action == "undo" ? redo : undo;
            if (from.isEmpty()) return;
            auto inverse = apply(from.getLast());
            from.removeLast();
            if (inverse.size()) to.add(std::move(inverse));
        }
        persist();
    }

private:
    // Alternating index and physical value pairs. One sorted ID table keeps
    // the session small and preserves bindings on parameter reordering.
    var apply(const var& patch) {
        if (!patch.isArray() || patch.size() % 2 || patch.size() > int(2 * parameterCount)) return {};
        std::array<bool, parameterCount> changed {};
        Values next {};
        Array<var> inverse;
        for (int i = 0; i < patch.size(); i += 2) {
            if (!patch[i].isInt() || size_t(int(patch[i])) >= parameterCount) return {};
            const auto id = order[int(patch[i])];
            const auto& value = patch[i + 1];
            if (!value.isDouble() && !value.isInt() && !value.isInt64()) return {};
            const float v = value;
            const auto& spec = parameters[id];
            if (changed[id] || !std::isfinite(v) || v < spec.minimum || v > spec.maximum ||
                (spec.count && spec.choices[spec.index(v)].value != v)) return {};
            const auto current = source.read(id);
            if (current == v) continue;
            changed[id] = true;
            next[id] = v;
            inverse.add(position[id]);
            inverse.add(current);
        }
        const Processor::Batch transaction(source);
        for (size_t i = 0; i < parameterCount; ++i) {
            if (!changed[i]) continue;
            source.controls[i]->beginChangeGesture();
            source.set(i, next[i]);
            source.controls[i]->endChangeGesture();
        }
        return var(std::move(inverse));
    }

    void remember(var patch) {
        undo.add(std::move(patch));
        redo.clear();
    }

    void sync() {
        const auto version = source.restores.load();
        if (version == restored) return;
        restored = version;
        a = b = var{};
        undo.clear();
        redo.clear();
        const auto state = JSON::parse(source.session())["native"];
        if (!state.isObject() || state["ids"] != var(ids)) return;
        a = state["a"];
        b = state["b"];
        if (auto* entries = state["undo"].getArray()) undo = *entries;
        if (auto* entries = state["redo"].getArray()) redo = *entries;
    }

    void persist() {
        while (undo.size() > 32) undo.remove(0);
        while (redo.size() > 32) redo.remove(0);
        var session = JSON::parse(source.session());
        var state(new DynamicObject());
        session.getDynamicObject()->setProperty("native", state);
        auto& data = *state.getDynamicObject();
        data.setProperty("ids", ids);
        data.setProperty("a", a);
        data.setProperty("b", b);
        for (;;) {
            data.setProperty("undo", undo);
            data.setProperty("redo", redo);
            auto text = JSON::toString(session, true, 17);
            if (text.getNumBytesAsUTF8() <= 65536) {
                if (source.restores.load() == restored) source.saveSession(text);
                return;
            }
            if (undo.isEmpty() && redo.isEmpty()) return;
            (undo.size() >= redo.size() ? undo : redo).remove(0);
        }
    }

    Processor& source;
    bool enabled = false;
    unsigned restored = ~0u;
    std::array<bool, parameterCount> active {};
    std::array<unsigned, parameterCount> versions {};
    Values before {};
    std::array<size_t, parameterCount> order {};
    std::array<int, parameterCount> position {};
    Array<var> ids, undo, redo;
    var a, b;
};

} // namespace mud::host
