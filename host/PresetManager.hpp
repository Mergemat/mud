#pragma once

#include <juce_core/juce_core.h>
#include <algorithm>
#include <array>
#include <atomic>
#include <cmath>
#include <cstdint>
#include <cstring>
#include <vector>

#if !JUCE_WINDOWS
 #include <cstdio>
 #include <fcntl.h>
 #include <unistd.h>
#endif

namespace mud::host {

using juce::CriticalSection;
using juce::DynamicObject;
using juce::File;
using juce::FileOutputStream;
using juce::JSON;
using juce::Random;
using juce::ScopedLock;
using juce::String;
using juce::StringArray;
using juce::SystemStats;
using juce::Time;
using juce::var;

enum class PresetScope { Init, Factory, User, Imported };

inline String presetScopeToString(PresetScope scope) {
    switch (scope) {
        case PresetScope::Init:     return "init";
        case PresetScope::Factory:  return "factory";
        case PresetScope::User:     return "user";
        case PresetScope::Imported: return "imported";
    }
    return "init";
}

inline PresetScope presetScopeFromString(const String& s) {
    if (s == "factory")  return PresetScope::Factory;
    if (s == "user")     return PresetScope::User;
    if (s == "imported") return PresetScope::Imported;
    return PresetScope::Init;
}

struct PresetEntry {
    PresetScope scope = PresetScope::Init;
    String id;
    String name;
    String category;
    String author;
    StringArray tags;
    String notes;
    File file;
    Values values {};
};

struct ActivePresetState {
    PresetScope scope = PresetScope::Init;
    String id { "init" };
    String name { "Init" };
    String category;
    String author;
    StringArray tags;
    String notes;
    String filePath;
    Values baseline {};
};

enum class SavePresetResult { Saved, NeedsSaveAs, AlreadyExists, InvalidName, Failed };

class PresetManager final {
public:
    static constexpr const char* kPresetFormat = "mud.preset";
    static constexpr const char* kStateFormat  = "mud.state";
    static constexpr int kFormatVersion = 1;
    static constexpr int64_t kMaxFileBytes = 16 * 1024 * 1024;

    static Values defaultValues() noexcept {
        Values v {};
        for (size_t i = 0; i < parameterCount; ++i) v[i] = parameters[i].initial;
        return v;
    }

    static bool valuesDiffer(const Values& a, const Values& b) noexcept {
        for (size_t i = 0; i < parameterCount; ++i) {
            const auto& p = parameters[i];
            if (p.count > 0) {
                if (p.index(a[i]) != p.index(b[i])) return true;
            } else if (std::strcmp(p.unit, "Bool") == 0) {
                if ((a[i] >= 0.5f) != (b[i] >= 0.5f)) return true;
            } else {
                const float tol = 1.0e-5f * std::max(1.0e-6f, p.maximum - p.minimum);
                if (std::abs(a[i] - b[i]) > tol) return true;
            }
        }
        return false;
    }

    static bool isWindowsReservedName(const String& raw) {
        const auto dot = raw.indexOfChar('.');
        const auto base = (dot >= 0 ? raw.substring(0, dot) : raw).trim().toUpperCase();
        if (base == "CON" || base == "PRN" || base == "AUX" || base == "NUL") return true;
        if (base.length() == 4 && (base.startsWith("COM") || base.startsWith("LPT"))) {
            const auto d = base[3];
            if (d >= '1' && d <= '9') return true;
        }
        return false;
    }

    static String sanitizeFilenameSegment(const String& raw, bool allowEmpty = false) {
        const auto trimmed = raw.trim();
        if (trimmed.isEmpty() || trimmed == "." || trimmed == "..")
            return allowEmpty ? String() : String("Untitled");

        String cleaned;
        for (int i = 0; i < trimmed.length(); ++i) {
            const auto ch = trimmed[i];
            if (ch < 32 || ch == 127) continue;
            if (ch == '<' || ch == '>' || ch == ':' || ch == '"' ||
                ch == '/' || ch == '\\' || ch == '|' || ch == '?' || ch == '*')
                continue;
            cleaned += ch;
        }
        cleaned = cleaned.trim();
        while (cleaned.endsWithChar('.') || cleaned.endsWithChar(' '))
            cleaned = cleaned.dropLastCharacters(1);
        while (cleaned.startsWithChar('.'))
            cleaned = cleaned.substring(1).trimStart();

        if (cleaned.length() > 120) {
            cleaned = cleaned.substring(0, 120).trimEnd();
            while (cleaned.endsWithChar('.') || cleaned.endsWithChar(' '))
                cleaned = cleaned.dropLastCharacters(1);
        }
        if (cleaned.isEmpty() || cleaned == "." || cleaned == "..")
            return allowEmpty ? String() : String("Untitled");
        if (isWindowsReservedName(cleaned))
            cleaned = "_" + cleaned;
        return cleaned;
    }

    static bool validateAndNormalizeCategory(const String& rawCategory, String& outCategory, String* errorOut = nullptr) {
        outCategory.clear();
        const auto trimmed = rawCategory.trim();
        if (trimmed.isEmpty()) return true;

        StringArray parts;
        String current;
        for (int i = 0; i < trimmed.length(); ++i) {
            const auto ch = trimmed[i];
            if (ch == '/' || ch == '\\') {
                if (current.isNotEmpty()) {
                    parts.add(current);
                    current.clear();
                }
            } else {
                current += ch;
            }
        }
        if (current.isNotEmpty()) parts.add(current);

        StringArray normalized;
        for (const auto& seg : parts) {
            const auto t = seg.trim();
            if (t == "." || t == "..") {
                if (errorOut) *errorOut = "Category cannot contain '.' or '..'";
                return false;
            }
            const auto safe = sanitizeFilenameSegment(t, true);
            if (safe.isEmpty()) {
                if (errorOut) *errorOut = "Category contains invalid characters";
                return false;
            }
            normalized.add(safe);
        }
        outCategory = normalized.joinIntoString("/");
        return true;
    }

    static File defaultUserPresetDirectory(const String& vendor, const String& plugin) {
        const auto v = sanitizeFilenameSegment(vendor.isNotEmpty() ? vendor : String("MUD"), false);
        const auto p = sanitizeFilenameSegment(plugin.isNotEmpty() ? plugin : String("Plugin"), false);
       #if JUCE_MAC
        return File::getSpecialLocation(File::userHomeDirectory)
            .getChildFile("Library").getChildFile("Audio").getChildFile("Presets")
            .getChildFile(v).getChildFile(p);
       #elif JUCE_WINDOWS
        return File::getSpecialLocation(File::userDocumentsDirectory)
            .getChildFile(v).getChildFile(p).getChildFile("Presets");
       #else
        const auto xdg = SystemStats::getEnvironmentVariable("XDG_DATA_HOME", {});
        const File base = (xdg.isNotEmpty() && File::isAbsolutePath(xdg))
            ? File(xdg)
            : File::getSpecialLocation(File::userHomeDirectory).getChildFile(".local").getChildFile("share");
        return base.getChildFile(v).getChildFile(p).getChildFile("Presets");
       #endif
    }

    static bool resolveSafeUserPresetFile(const File& userRoot, const String& category, const String& rawName,
                                          File& outFile, String& outCleanName, String& outCleanCategory,
                                          String* errorOut = nullptr) {
        const auto trimmedName = rawName.trim();
        if (trimmedName.isEmpty() || trimmedName == "." || trimmedName == ".." ||
            trimmedName.contains("..") || trimmedName.containsAnyOf("/\\")) {
            if (errorOut) *errorOut = "Invalid preset name";
            return false;
        }
        outCleanName = sanitizeFilenameSegment(trimmedName, true);
        if (outCleanName.isEmpty()) {
            if (errorOut) *errorOut = "Preset name contains only invalid characters";
            return false;
        }
        if (!validateAndNormalizeCategory(category, outCleanCategory, errorOut))
            return false;

        File dir = userRoot;
        if (outCleanCategory.isNotEmpty()) {
            StringArray segs;
            segs.addTokens(outCleanCategory, "/", "");
            for (const auto& s : segs) dir = dir.getChildFile(s);
        }
        outFile = dir.getChildFile(outCleanName + ".mudpreset");
        if (!outFile.isAChildOf(userRoot)) {
            if (errorOut) *errorOut = "Preset path escapes user presets directory";
            return false;
        }
        if (outFile.isSymbolicLink()) {
            if (errorOut) *errorOut = "Refusing to write to a symbolic link";
            return false;
        }
        return true;
    }

    static bool atomicWriteUtf8(const File& target, const String& text, String* errorOut = nullptr) {
        const auto parent = target.getParentDirectory();
        if (!parent.exists() && !parent.createDirectory()) {
            if (errorOut) *errorOut = "Could not create directory: " + parent.getFullPathName();
            return false;
        }
        static std::atomic<uint64_t> counter { 0 };
        const uint64_t seq = ++counter;
        const uint64_t rnd = static_cast<uint64_t>(Random::getSystemRandom().nextInt64());
        const String nonce = String::toHexString(static_cast<juce::int64>(rnd ^ (seq * 0x9e3779b97f4a7c15ULL)));
        const File tmp = parent.getChildFile(target.getFileName() + ".tmp." + nonce);

        const auto* utf8 = text.toRawUTF8();
        const size_t len = text.getNumBytesAsUTF8();
        bool wrote = false;
        {
            FileOutputStream stream(tmp);
            if (stream.openedOk()) {
                if (len == 0 || stream.write(utf8, len)) {
                    stream.flush();
                    wrote = stream.getStatus().wasOk();
                }
            }
        }
        if (!wrote) {
            tmp.deleteFile();
            if (errorOut) *errorOut = "Failed writing temporary preset file";
            return false;
        }
       #if !JUCE_WINDOWS
        if (const int fd = ::open(tmp.getFullPathName().toRawUTF8(), O_RDONLY); fd >= 0) {
            ::fsync(fd);
            ::close(fd);
        }
        if (::rename(tmp.getFullPathName().toRawUTF8(), target.getFullPathName().toRawUTF8()) != 0) {
            tmp.deleteFile();
            if (errorOut) *errorOut = "Failed to commit preset file atomically";
            return false;
        }
        return true;
       #else
        if (!tmp.moveFileTo(target)) {
            tmp.deleteFile();
            if (errorOut) *errorOut = "Failed to replace preset file";
            return false;
        }
        return true;
       #endif
    }

    static var encodeParamsObject(const Values& values) {
        auto* obj = new DynamicObject();
        for (size_t i = 0; i < parameterCount; ++i) {
            const auto& p = parameters[i];
            if (std::strcmp(p.unit, "Bool") == 0) {
                obj->setProperty(p.id, values[i] >= 0.5f);
            } else if (p.count > 0) {
                obj->setProperty(p.id, String::fromUTF8(p.choices[p.index(values[i])].label));
            } else {
                const float clamped = std::isfinite(values[i])
                    ? std::clamp(values[i], p.minimum, p.maximum) : p.initial;
                obj->setProperty(p.id, static_cast<double>(clamped));
            }
        }
        return var(obj);
    }

    static void decodeParamsObject(const var& paramsVar, Values& outValues) {
        outValues = defaultValues();
        const auto* obj = paramsVar.getDynamicObject();
        if (!obj) return;
        const auto& props = obj->getProperties();
        for (int k = 0; k < props.size(); ++k) {
            const auto key = props.getName(k).toString();
            const auto& val = props.getValueAt(k);
            for (size_t i = 0; i < parameterCount; ++i) {
                if (key != parameters[i].id) continue;
                const auto& p = parameters[i];
                if (std::strcmp(p.unit, "Bool") == 0) {
                    if (val.isBool()) {
                        outValues[i] = bool(val) ? p.maximum : p.minimum;
                    } else if (val.isDouble() || val.isInt() || val.isInt64()) {
                        const double d = val;
                        if (std::isfinite(d)) outValues[i] = d >= 0.5 ? p.maximum : p.minimum;
                    }
                } else if (p.count > 0) {
                    if (val.isString()) {
                        const auto lbl = val.toString();
                        int matched = -1;
                        for (int c = 0; c < p.count; ++c) {
                            if (lbl == String::fromUTF8(p.choices[c].label)) { matched = c; break; }
                        }
                        if (matched < 0) {
                            for (int c = 0; c < p.count; ++c) {
                                if (lbl.equalsIgnoreCase(String::fromUTF8(p.choices[c].label))) { matched = c; break; }
                            }
                        }
                        if (matched >= 0) outValues[i] = p.choices[matched].value;
                    } else if (val.isDouble() || val.isInt() || val.isInt64()) {
                        const double d = val;
                        if (std::isfinite(d)) {
                            const float clamped = float(std::clamp(d, double(p.minimum), double(p.maximum)));
                            outValues[i] = p.choices[p.index(clamped)].value;
                        }
                    }
                } else {
                    if (val.isDouble() || val.isInt() || val.isInt64()) {
                        const double d = val;
                        if (std::isfinite(d))
                            outValues[i] = float(std::clamp(d, double(p.minimum), double(p.maximum)));
                    }
                }
                break;
            }
        }
    }

    static bool isExactVersionOne(const var& v) {
        if (v.isInt() || v.isInt64()) return static_cast<juce::int64>(v) == kFormatVersion;
        if (v.isDouble()) {
            const double d = v;
            return std::isfinite(d) && d == double(kFormatVersion);
        }
        return false;
    }

    static var buildPluginIdentityObject() {
        auto* obj = new DynamicObject();
        obj->setProperty("code", String::fromUTF8(pluginCode));
        obj->setProperty("name", String::fromUTF8(pluginName));
        obj->setProperty("vendor", String::fromUTF8(pluginVendor));
        obj->setProperty("version", String::fromUTF8(pluginVersion));
        return var(obj);
    }

    static bool parsePresetVar(const var& root, PresetEntry& out, bool requirePluginCode,
                               const String& fallbackName = {}, const String& fallbackCategory = {},
                               String* errorOut = nullptr) {
        if (!root.isObject()) {
            if (errorOut) *errorOut = "Preset is not a JSON object";
            return false;
        }
        if (!root["format"].isString() || root["format"].toString() != kPresetFormat) {
            if (errorOut) *errorOut = "Unsupported preset format (expected mud.preset)";
            return false;
        }
        if (!isExactVersionOne(root["version"])) {
            if (errorOut) *errorOut = "Unsupported preset version (expected 1)";
            return false;
        }
        const auto pluginObj = root["plugin"];
        if (pluginObj.isObject()) {
            String code = pluginObj["code"].isString() ? pluginObj["code"].toString() : String();
            if (code.isEmpty() && pluginObj["id"].isString()) code = pluginObj["id"].toString();
            if (code.isNotEmpty() && code != String::fromUTF8(pluginCode)) {
                if (errorOut) *errorOut = "Preset belongs to a different plugin (" + code + ")";
                return false;
            }
            if (requirePluginCode && code.isEmpty()) {
                if (errorOut) *errorOut = "Preset is missing plugin.code";
                return false;
            }
        } else if (requirePluginCode) {
            if (errorOut) *errorOut = "Preset is missing plugin identity object";
            return false;
        }

        const auto paramsObj = root["params"];
        if (!paramsObj.isObject()) {
            if (errorOut) *errorOut = "Preset is missing params object";
            return false;
        }

        out = PresetEntry{};
        const auto meta = root["meta"];
        if (meta.isObject()) {
            if (meta["name"].isString()) out.name = meta["name"].toString().trim();
            if (meta["category"].isString()) out.category = meta["category"].toString().trim();
            if (meta["author"].isString()) out.author = meta["author"].toString();
            if (meta["notes"].isString()) out.notes = meta["notes"].toString();
            if (auto* tags = meta["tags"].getArray()) {
                for (const auto& t : *tags)
                    if (t.isString()) out.tags.add(t.toString());
            }
        }
        if (out.name.isEmpty()) out.name = fallbackName.trim();
        if (out.name.isEmpty()) out.name = "Untitled";
        if (out.category.isEmpty()) out.category = fallbackCategory.trim();

        decodeParamsObject(paramsObj, out.values);
        return true;
    }

    static bool parsePresetJson(const String& text, PresetEntry& out, bool requirePluginCode,
                                const String& fallbackName = {}, const String& fallbackCategory = {},
                                String* errorOut = nullptr) {
        var parsed;
        const auto result = JSON::parse(text, parsed);
        if (result.failed()) {
            if (errorOut) *errorOut = "Invalid preset JSON: " + result.getErrorMessage();
            return false;
        }
        return parsePresetVar(parsed, out, requirePluginCode, fallbackName, fallbackCategory, errorOut);
    }

    static String serializePresetJson(const String& name, const String& category,
                                      const String& author, const StringArray& tags,
                                      const String& notes, const Values& values) {
        auto* root = new DynamicObject();
        root->setProperty("format", String(kPresetFormat));
        root->setProperty("version", kFormatVersion);
        root->setProperty("plugin", buildPluginIdentityObject());

        auto* meta = new DynamicObject();
        meta->setProperty("name", name);
        meta->setProperty("category", category);
        meta->setProperty("author", author);
        juce::Array<var> tagArray;
        for (const auto& t : tags) tagArray.add(t);
        meta->setProperty("tags", var(tagArray));
        meta->setProperty("notes", notes);
        root->setProperty("meta", var(meta));

        root->setProperty("params", encodeParamsObject(values));
        return JSON::toString(var(root), false, 9);
    }

    PresetManager(const String& factoryBundleJson = {}, File customUserDir = {})
        : userDir(customUserDir != File{} ? std::move(customUserDir)
                                          : defaultUserPresetDirectory(String::fromUTF8(pluginVendor),
                                                                       String::fromUTF8(pluginName))) {
        loadFactoryBundle(factoryBundleJson);
        active.scope = PresetScope::Init;
        active.id = "init";
        active.name = "Init";
        active.baseline = defaultValues();
        rescanUserPresets();
    }

    const File& userDirectory() const noexcept { return userDir; }
    unsigned getRevision() const noexcept { return revision.load(std::memory_order_acquire); }

    // --- Factory Program Menu API ([Init, ...FactoryPresets]) ---

    int getNumPrograms() const {
        const ScopedLock sl(lock);
        return 1 + int(factoryPresets.size());
    }

    String getProgramName(int index) const {
        const ScopedLock sl(lock);
        if (index == 0) return "Init";
        if (index > 0 && size_t(index - 1) < factoryPresets.size())
            return factoryPresets[size_t(index - 1)].name;
        return {};
    }

    int getCurrentProgramIndex() const {
        const ScopedLock sl(lock);
        if (active.scope == PresetScope::Factory) {
            for (size_t i = 0; i < factoryPresets.size(); ++i)
                if (factoryPresets[i].id == active.id) return int(i + 1);
        }
        return 0;
    }

    bool shouldIgnoreHostProgramChange(int index) noexcept {
        if (index != 0) {
            suppressHostProgramZero.store(false, std::memory_order_release);
            return false;
        }
        if (suppressHostProgramZero.exchange(false, std::memory_order_acq_rel)) {
            const double dt = Time::getMillisecondCounterHiRes() - stateRestoredAtMs.load(std::memory_order_acquire);
            if (dt >= 0.0 && dt < 500.0) return true;
        }
        return false;
    }

    bool selectFactoryProgram(int index, Values& outValues) {
        const ScopedLock sl(lock);
        if (index == 0) {
            applyInitLocked(outValues);
            return true;
        }
        if (index < 1 || size_t(index - 1) >= factoryPresets.size()) return false;
        applyEntryLocked(factoryPresets[size_t(index - 1)], outValues);
        return true;
    }

    // --- Full Catalog ([Init, ...Factory, ...User]) ---

    std::vector<PresetEntry> catalog() const {
        const ScopedLock sl(lock);
        std::vector<PresetEntry> all;
        all.reserve(1 + factoryPresets.size() + userPresets.size());
        PresetEntry init;
        init.scope = PresetScope::Init;
        init.id = "init";
        init.name = "Init";
        init.values = defaultValues();
        all.push_back(std::move(init));
        for (const auto& f : factoryPresets) all.push_back(f);
        for (const auto& u : userPresets) all.push_back(u);
        return all;
    }

    std::vector<PresetEntry> getFactoryPresets() const {
        const ScopedLock sl(lock);
        return factoryPresets;
    }

    std::vector<PresetEntry> getUserPresets() const {
        const ScopedLock sl(lock);
        return userPresets;
    }

    ActivePresetState getActiveState() const {
        const ScopedLock sl(lock);
        return active;
    }

    bool isDirty(const Values& current) const {
        const ScopedLock sl(lock);
        return valuesDiffer(current, active.baseline);
    }

    String displayLabel(const Values& current) const {
        const ScopedLock sl(lock);
        const bool dirty = valuesDiffer(current, active.baseline);
        return dirty ? (active.name + " *") : active.name;
    }

    bool canSaveInPlace() const {
        const ScopedLock sl(lock);
        return active.scope == PresetScope::User && active.filePath.isNotEmpty();
    }

    bool canRenameOrDeleteActive() const {
        const ScopedLock sl(lock);
        return active.scope == PresetScope::User && active.filePath.isNotEmpty() && File(active.filePath).existsAsFile();
    }

    void loadInit(Values& outValues) {
        suppressHostProgramZero.store(false, std::memory_order_release);
        const ScopedLock sl(lock);
        applyInitLocked(outValues);
    }

    bool loadById(const String& id, Values& outValues) {
        suppressHostProgramZero.store(false, std::memory_order_release);
        const ScopedLock sl(lock);
        if (id == "init") {
            applyInitLocked(outValues);
            return true;
        }
        for (const auto& f : factoryPresets) {
            if (f.id == id) { applyEntryLocked(f, outValues); return true; }
        }
        for (const auto& u : userPresets) {
            if (u.id == id) { applyEntryLocked(u, outValues); return true; }
        }
        return false;
    }

    bool stepPreset(int delta, Values& outValues) {
        suppressHostProgramZero.store(false, std::memory_order_release);
        const ScopedLock sl(lock);
        const size_t total = 1 + factoryPresets.size() + userPresets.size();
        if (total == 0) return false;

        int currentIdx = -1;
        if (active.id == "init") currentIdx = 0;
        if (currentIdx < 0) {
            for (size_t i = 0; i < factoryPresets.size(); ++i)
                if (factoryPresets[i].id == active.id) { currentIdx = int(1 + i); break; }
        }
        if (currentIdx < 0) {
            for (size_t i = 0; i < userPresets.size(); ++i)
                if (userPresets[i].id == active.id) { currentIdx = int(1 + factoryPresets.size() + i); break; }
        }

        int nextIdx = 0;
        if (currentIdx < 0) {
            nextIdx = delta >= 0 ? 0 : int(total - 1);
        } else {
            nextIdx = ((currentIdx + delta) % int(total) + int(total)) % int(total);
        }

        if (nextIdx == 0) {
            applyInitLocked(outValues);
        } else if (size_t(nextIdx - 1) < factoryPresets.size()) {
            applyEntryLocked(factoryPresets[size_t(nextIdx - 1)], outValues);
        } else {
            const size_t ui = size_t(nextIdx - 1) - factoryPresets.size();
            applyEntryLocked(userPresets[ui], outValues);
        }
        return true;
    }

    void rescanUserPresets() {
        std::vector<PresetEntry> scanned;
        if (userDir.isDirectory()) scanDirectoryRecursive(userDir, {}, scanned);
        std::sort(scanned.begin(), scanned.end(), [](const PresetEntry& a, const PresetEntry& b) {
            const int c = a.category.compareIgnoreCase(b.category);
            if (c != 0) return c < 0;
            const int n = a.name.compareIgnoreCase(b.name);
            if (n != 0) return n < 0;
            return a.id < b.id;
        });

        const ScopedLock sl(lock);
        userPresets = std::move(scanned);
        if (active.scope == PresetScope::User && active.filePath.isNotEmpty()) {
            const File activeFile(active.filePath);
            for (const auto& u : userPresets) {
                if (u.file == activeFile) {
                    active.id = u.id;
                    active.name = u.name;
                    active.category = u.category;
                    break;
                }
            }
        }
        revision.fetch_add(1, std::memory_order_release);
    }

    SavePresetResult saveCurrentUserPreset(const Values& currentValues, String* errorOut = nullptr) {
        File target;
        String name, category, author, notes;
        StringArray tags;
        {
            const ScopedLock sl(lock);
            if (active.scope != PresetScope::User || active.filePath.isEmpty())
                return SavePresetResult::NeedsSaveAs;
            target = File(active.filePath);
            if (!target.isAChildOf(userDir) || target.isSymbolicLink())
                return SavePresetResult::NeedsSaveAs;
            name = active.name;
            category = active.category;
            author = active.author;
            tags = active.tags;
            notes = active.notes;
        }
        const auto json = serializePresetJson(name, category, author, tags, notes, currentValues);
        if (!atomicWriteUtf8(target, json, errorOut))
            return SavePresetResult::Failed;

        rescanUserPresets();
        {
            const ScopedLock sl(lock);
            active.baseline = currentValues;
            revision.fetch_add(1, std::memory_order_release);
        }
        return SavePresetResult::Saved;
    }

    SavePresetResult saveUserPresetAs(const String& rawName, const String& rawCategory,
                                      const Values& currentValues, bool allowOverwrite,
                                      String* errorOut = nullptr) {
        File target;
        String cleanName, cleanCat;
        if (!resolveSafeUserPresetFile(userDir, rawCategory, rawName, target, cleanName, cleanCat, errorOut))
            return SavePresetResult::InvalidName;
        if (!allowOverwrite && target.existsAsFile())
            return SavePresetResult::AlreadyExists;

        String author, notes;
        StringArray tags;
        {
            const ScopedLock sl(lock);
            author = active.author;
            tags = active.tags;
            notes = active.notes;
        }
        const auto json = serializePresetJson(cleanName, cleanCat, author, tags, notes, currentValues);
        if (!atomicWriteUtf8(target, json, errorOut))
            return SavePresetResult::Failed;

        rescanUserPresets();
        {
            const ScopedLock sl(lock);
            active.scope = PresetScope::User;
            active.id = makeUserId(userDir, target);
            active.name = cleanName;
            active.category = cleanCat;
            active.author = author;
            active.tags = tags;
            active.notes = notes;
            active.filePath = target.getFullPathName();
            active.baseline = currentValues;
            revision.fetch_add(1, std::memory_order_release);
        }
        return SavePresetResult::Saved;
    }

    SavePresetResult renameActiveUserPreset(const String& rawNewName, String* errorOut = nullptr) {
        File oldFile;
        String category, author, notes;
        StringArray tags;
        Values values {};
        {
            const ScopedLock sl(lock);
            if (active.scope != PresetScope::User || active.filePath.isEmpty()) {
                if (errorOut) *errorOut = "Only user presets can be renamed";
                return SavePresetResult::Failed;
            }
            oldFile = File(active.filePath);
            if (!oldFile.existsAsFile() || !oldFile.isAChildOf(userDir)) {
                if (errorOut) *errorOut = "Active user preset file no longer exists";
                return SavePresetResult::Failed;
            }
            category = active.category;
            author = active.author;
            tags = active.tags;
            notes = active.notes;
            values = active.baseline;
        }

        // Preserve stored file values if readable, updating meta.name.
        PresetEntry existing;
        if (oldFile.getSize() > 0 && oldFile.getSize() <= kMaxFileBytes) {
            if (parsePresetJson(oldFile.loadFileAsString(), existing, false)) {
                values = existing.values;
                author = existing.author;
                tags = existing.tags;
                notes = existing.notes;
            }
        }

        File newFile;
        String cleanName, cleanCat;
        if (!resolveSafeUserPresetFile(userDir, category, rawNewName, newFile, cleanName, cleanCat, errorOut))
            return SavePresetResult::InvalidName;

        const bool samePath = (newFile == oldFile);
        if (!samePath && newFile.existsAsFile()) {
            if (errorOut) *errorOut = "A preset named '" + cleanName + "' already exists";
            return SavePresetResult::AlreadyExists;
        }

        const auto json = serializePresetJson(cleanName, cleanCat, author, tags, notes, values);
        if (!atomicWriteUtf8(newFile, json, errorOut))
            return SavePresetResult::Failed;
        if (!samePath)
            oldFile.deleteFile();

        rescanUserPresets();
        {
            const ScopedLock sl(lock);
            active.id = makeUserId(userDir, newFile);
            active.name = cleanName;
            active.category = cleanCat;
            active.filePath = newFile.getFullPathName();
            revision.fetch_add(1, std::memory_order_release);
        }
        return SavePresetResult::Saved;
    }

    bool deleteActiveUserPreset(String* errorOut = nullptr) {
        File target;
        {
            const ScopedLock sl(lock);
            if (active.scope != PresetScope::User || active.filePath.isEmpty()) {
                if (errorOut) *errorOut = "Only user presets can be deleted";
                return false;
            }
            target = File(active.filePath);
            if (!target.isAChildOf(userDir) || target.isSymbolicLink()) {
                if (errorOut) *errorOut = "Refusing to delete preset outside user presets folder";
                return false;
            }
        }
        if (target.existsAsFile() && !target.deleteFile()) {
            if (errorOut) *errorOut = "Could not delete " + target.getFileName();
            return false;
        }
        rescanUserPresets();
        {
            const ScopedLock sl(lock);
            active.scope = PresetScope::Init;
            active.id = "init";
            active.name = "Init";
            active.category.clear();
            active.filePath.clear();
            active.baseline = defaultValues();
            revision.fetch_add(1, std::memory_order_release);
        }
        return true;
    }

    String exportToClipboardText(const Values& currentValues) const {
        const ScopedLock sl(lock);
        return serializePresetJson(active.name, active.category, active.author, active.tags, active.notes, currentValues);
    }

    bool importFromJsonText(const String& text, Values& outValues, String* errorOut = nullptr,
                            const String& fallbackName = "Pasted Preset") {
        PresetEntry parsed;
        if (!parsePresetJson(text, parsed, true, fallbackName, {}, errorOut))
            return false;
        suppressHostProgramZero.store(false, std::memory_order_release);
        const ScopedLock sl(lock);
        outValues = parsed.values;
        active.scope = PresetScope::Imported;
        active.id = "imported:" + parsed.name;
        active.name = parsed.name;
        active.category = parsed.category;
        active.author = parsed.author;
        active.tags = parsed.tags;
        active.notes = parsed.notes;
        active.filePath.clear();
        active.baseline = parsed.values;
        revision.fetch_add(1, std::memory_order_release);
        return true;
    }

    bool exportToFile(const File& dest, const Values& currentValues, String* errorOut = nullptr) const {
        if (dest.isSymbolicLink()) {
            if (errorOut) *errorOut = "Refusing to export to a symbolic link";
            return false;
        }
        const auto name = dest.getFileNameWithoutExtension().isNotEmpty()
            ? dest.getFileNameWithoutExtension()
            : getActiveState().name;
        String category, author, notes;
        StringArray tags;
        {
            const ScopedLock sl(lock);
            category = active.category;
            author = active.author;
            tags = active.tags;
            notes = active.notes;
        }
        const auto json = serializePresetJson(name, category, author, tags, notes, currentValues);
        return atomicWriteUtf8(dest, json, errorOut);
    }

    bool importFromFile(const File& src, Values& outValues, String* errorOut = nullptr) {
        if (!src.existsAsFile() || src.getSize() <= 0 || src.getSize() > kMaxFileBytes) {
            if (errorOut) *errorOut = "Cannot read preset file: " + src.getFileName();
            return false;
        }
        return importFromJsonText(src.loadFileAsString(), outValues, errorOut, src.getFileNameWithoutExtension());
    }

    void revealUserPresetsFolder() const {
        if (!userDir.exists()) userDir.createDirectory();
        userDir.revealToUser();
    }

    // --- Clean UTF-8 JSON DAW State (zero legacy XML) ---

    String serializeDawState(const Values& liveValues, const String& sessionJson,
                             bool hasAuBypass, bool auBypass, const String& sampleRef = {}) const {
        auto* root = new DynamicObject();
        root->setProperty("format", String(kStateFormat));
        root->setProperty("version", kFormatVersion);
        root->setProperty("plugin", buildPluginIdentityObject());
        root->setProperty("params", encodeParamsObject(liveValues));

        {
            const ScopedLock sl(lock);
            auto* presetObj = new DynamicObject();
            presetObj->setProperty("scope", presetScopeToString(active.scope));
            presetObj->setProperty("id", active.id);
            presetObj->setProperty("name", active.name);
            presetObj->setProperty("category", active.category);
            presetObj->setProperty("file", active.filePath);
            presetObj->setProperty("baseline", encodeParamsObject(active.baseline));
            root->setProperty("preset", var(presetObj));
        }

        if (hasAuBypass) root->setProperty("auBypass", auBypass);
        if (sampleRef.isNotEmpty()) root->setProperty("sample", sampleRef);

        var sessionVar = JSON::parse(sessionJson);
        if (sessionVar.isObject()) root->setProperty("session", sessionVar);
        else root->setProperty("session", var(new DynamicObject()));

        return JSON::toString(var(root), true, 9);
    }

    bool deserializeDawState(const String& text, Values& outValues, String& outSessionJson,
                             bool& outHasAuBypass, bool& outAuBypass, String& outSampleRef) {
        var root;
        if (JSON::parse(text, root).failed() || !root.isObject()) return false;
        if (!root["format"].isString() || root["format"].toString() != kStateFormat) return false;
        if (!isExactVersionOne(root["version"])) return false;

        const auto pluginObj = root["plugin"];
        if (!pluginObj.isObject()) return false;
        String code = pluginObj["code"].isString() ? pluginObj["code"].toString() : String();
        if (code.isEmpty() && pluginObj["id"].isString()) code = pluginObj["id"].toString();
        if (code != String::fromUTF8(pluginCode)) return false;

        const auto paramsObj = root["params"];
        if (!paramsObj.isObject()) return false;
        decodeParamsObject(paramsObj, outValues);

        outHasAuBypass = root.hasProperty("auBypass") && root["auBypass"].isBool();
        outAuBypass = outHasAuBypass ? bool(root["auBypass"]) : false;
        outSampleRef = root["sample"].isString() ? root["sample"].toString() : String();

        const auto sessionVar = root["session"];
        if (sessionVar.isObject()) outSessionJson = JSON::toString(sessionVar, true, 17);
        else outSessionJson = "{}";

        ActivePresetState restored;
        restored.baseline = outValues;
        const auto presetObj = root["preset"];
        if (presetObj.isObject()) {
            restored.scope = presetScopeFromString(presetObj["scope"].toString());
            restored.id = presetObj["id"].isString() ? presetObj["id"].toString() : String("init");
            restored.name = presetObj["name"].isString() && presetObj["name"].toString().isNotEmpty()
                ? presetObj["name"].toString() : String("Init");
            restored.category = presetObj["category"].isString() ? presetObj["category"].toString() : String();
            restored.filePath = presetObj["file"].isString() ? presetObj["file"].toString() : String();
            if (presetObj["baseline"].isObject())
                decodeParamsObject(presetObj["baseline"], restored.baseline);
        }

        {
            const ScopedLock sl(lock);
            active = std::move(restored);
            stateRestoredAtMs.store(Time::getMillisecondCounterHiRes(), std::memory_order_release);
            suppressHostProgramZero.store(true, std::memory_order_release);
            revision.fetch_add(1, std::memory_order_release);
        }
        return true;
    }

private:
    static String makeFactoryId(const String& category, const String& name) {
        return category.isEmpty() ? ("factory:" + name) : ("factory:" + category + "/" + name);
    }

    static String makeUserId(const File& root, const File& file) {
        return "user:" + file.getRelativePathFrom(root).replaceCharacter('\\', '/');
    }

    void loadFactoryBundle(const String& bundleJson) {
        if (bundleJson.trim().isEmpty()) return;
        var parsed;
        if (JSON::parse(bundleJson, parsed).failed() || !parsed.isArray()) return;
        auto* arr = parsed.getArray();
        if (!arr) return;
        for (const auto& item : *arr) {
            PresetEntry entry;
            if (!parsePresetVar(item, entry, false)) continue;
            entry.scope = PresetScope::Factory;
            entry.id = makeFactoryId(entry.category, entry.name);
            factoryPresets.push_back(std::move(entry));
        }
    }

    void scanDirectoryRecursive(const File& dir, const String& relCat, std::vector<PresetEntry>& out) const {
        if (!dir.isDirectory() || dir.isSymbolicLink()) return;
        auto children = dir.findChildFiles(File::findFilesAndDirectories, false);
        children.sort();
        for (const auto& child : children) {
            const auto name = child.getFileName();
            if (name.startsWithChar('.') || child.isSymbolicLink()) continue;
            if (child.isDirectory()) {
                const auto subCat = relCat.isEmpty() ? name : (relCat + "/" + name);
                scanDirectoryRecursive(child, subCat, out);
            } else if (child.hasFileExtension(".mudpreset") && child.getSize() > 0 && child.getSize() <= kMaxFileBytes) {
                PresetEntry entry;
                if (parsePresetJson(child.loadFileAsString(), entry, true,
                                    child.getFileNameWithoutExtension(), relCat)) {
                    entry.scope = PresetScope::User;
                    entry.file = child;
                    entry.id = makeUserId(userDir, child);
                    out.push_back(std::move(entry));
                }
            }
        }
    }

    void applyInitLocked(Values& outValues) {
        outValues = defaultValues();
        active.scope = PresetScope::Init;
        active.id = "init";
        active.name = "Init";
        active.category.clear();
        active.author.clear();
        active.tags.clear();
        active.notes.clear();
        active.filePath.clear();
        active.baseline = outValues;
        revision.fetch_add(1, std::memory_order_release);
    }

    void applyEntryLocked(const PresetEntry& entry, Values& outValues) {
        outValues = entry.values;
        active.scope = entry.scope;
        active.id = entry.id;
        active.name = entry.name;
        active.category = entry.category;
        active.author = entry.author;
        active.tags = entry.tags;
        active.notes = entry.notes;
        active.filePath = entry.scope == PresetScope::User ? entry.file.getFullPathName() : String();
        active.baseline = entry.values;
        revision.fetch_add(1, std::memory_order_release);
    }

    File userDir;
    mutable CriticalSection lock;
    std::vector<PresetEntry> factoryPresets;
    std::vector<PresetEntry> userPresets;
    ActivePresetState active;
    std::atomic<unsigned> revision { 0 };
    std::atomic<bool> suppressHostProgramZero { false };
    std::atomic<double> stateRestoredAtMs { -1e9 };
};

} // namespace mud::host
