// Unit tests for host/PresetManager.hpp: .mudpreset v1 schema, sanitization,
// atomic writes, save/rename/delete, dirty baseline tracking, DAW JSON state,
// and DAW setCurrentProgram(0) post-restore trap guard.
#include <juce_core/juce_core.h>
#include <array>
#include <cassert>
#include <cmath>
#include <iostream>

namespace mud {
struct Choice { const char* label; float value; };
struct Parameter {
    const char* id; const char* label; const char* unit;
    float initial; float minimum; float maximum; float step; bool logarithmic; int version;
    const Choice* choices; int count;
    int index(float v) const noexcept {
        int best = 0; float bd = 1e30f;
        for (int i = 0; i < count; ++i) {
            float d = choices[i].value > v ? choices[i].value - v : v - choices[i].value;
            if (d < bd) { bd = d; best = i; }
        }
        return best;
    }
};

static constexpr Choice modeChoices[] = { {"Clean", 0.0f}, {"Warm", 1.0f}, {"Tape", 2.0f} };
static constexpr std::array<Parameter, 3> parameters = {{
    {"drive",  "Drive",  "dB",     6.0f, 0.0f, 36.0f, 0.0f, false, 1, nullptr, 0},
    {"bypass", "Bypass", "Bool",   0.0f, 0.0f,  1.0f, 1.0f, false, 1, nullptr, 0},
    {"mode",   "Mode",   "Choice", 0.0f, 0.0f,  2.0f, 0.0f, false, 1, modeChoices, 3},
}};
static constexpr const char* pluginCode    = "Tprs";
static constexpr const char* pluginName    = "TestPreset";
static constexpr const char* pluginVendor  = "MUDTest";
static constexpr const char* pluginVersion = "1.0.0";
} // namespace mud

namespace mud::host {
constexpr auto parameterCount = mud::parameters.size();
using Values = std::array<float, parameterCount>;
using mud::parameters;
using mud::pluginCode;
using mud::pluginName;
using mud::pluginVendor;
using mud::pluginVersion;
} // namespace mud::host

#include "PresetManager.hpp"

using namespace mud::host;

static void expect(bool cond, const char* msg) {
    if (!cond) {
        std::cerr << "FAIL: " << msg << std::endl;
        std::exit(1);
    }
}

int main() {
    // 1. Filename & category sanitization
    expect(PresetManager::sanitizeFilenameSegment("CON") == "_CON", "Windows CON reserved");
    expect(PresetManager::sanitizeFilenameSegment("nul.txt") == "_nul.txt", "Windows NUL reserved");
    expect(PresetManager::sanitizeFilenameSegment("com9") == "_com9", "Windows COM9 reserved");
    expect(PresetManager::sanitizeFilenameSegment("LPT1") == "_LPT1", "Windows LPT1 reserved");
    expect(PresetManager::sanitizeFilenameSegment("Warm:Tape<>?*") == "WarmTape", "strip illegal chars");
    expect(PresetManager::sanitizeFilenameSegment("..", true).isEmpty(), "reject ..");
    expect(PresetManager::sanitizeFilenameSegment(".", true).isEmpty(), "reject .");
    expect(PresetManager::sanitizeFilenameSegment("trailing...   ") == "trailing", "strip trailing dots/spaces");

    String normCat, err;
    expect(!PresetManager::validateAndNormalizeCategory("../escape", normCat, &err), "reject .. category");
    expect(!PresetManager::validateAndNormalizeCategory("Bass/../Secret", normCat, &err), "reject nested .. category");
    expect(PresetManager::validateAndNormalizeCategory("Analog/Tape", normCat, &err) && normCat == "Analog/Tape", "valid nested category");

    // 2. OS-standard user preset directory
    const auto osDir = PresetManager::defaultUserPresetDirectory("Acme", "Echo");
   #if JUCE_MAC
    expect(osDir.getFullPathName().endsWith("/Library/Audio/Presets/Acme/Echo"), "macOS AU-safe preset path");
   #elif JUCE_WINDOWS
    expect(osDir.getFullPathName().contains("Acme\\Echo\\Presets"), "Windows preset path");
   #else
    expect(osDir.getFullPathName().endsWith("/Acme/Echo/Presets"), "Linux preset path");
   #endif

    // 3. Isolated temporary user directory
    const auto tmpRoot = File::getSpecialLocation(File::tempDirectory)
        .getChildFile("mud-preset-test-" + String::toHexString(Random::getSystemRandom().nextInt64()));
    expect(tmpRoot.createDirectory(), "create temp root");
    struct Cleanup {
        File dir;
        ~Cleanup() { dir.deleteRecursively(); }
    } cleanup { tmpRoot };

    const String factoryBundle = R"([
      {
        "format": "mud.preset",
        "version": 1,
        "plugin": { "code": "Tprs", "name": "TestPreset", "vendor": "MUDTest", "version": "1.0.0" },
        "meta": { "name": "Warm Tape", "category": "Analog", "author": "MUDTest", "tags": ["warm"], "notes": "Tape warmth" },
        "params": { "drive": 14.0, "bypass": false, "mode": "Tape" }
      },
      {
        "format": "mud.preset",
        "version": 1,
        "plugin": { "code": "Tprs", "name": "TestPreset", "vendor": "MUDTest", "version": "1.0.0" },
        "meta": { "name": "Bypassed", "category": "Utility", "author": "MUDTest", "tags": [], "notes": "" },
        "params": { "bypass": true }
      }
    ])";

    PresetManager pm(factoryBundle, tmpRoot);
    expect(pm.getNumPrograms() == 3, "Init + 2 factory programs");
    expect(pm.getProgramName(0) == "Init", "program 0 is Init");
    expect(pm.getProgramName(1) == "Warm Tape", "program 1 is Warm Tape");
    expect(pm.getProgramName(2) == "Bypassed", "program 2 is Bypassed");

    // 4. Init & uniform baseline dirty tracking
    Values live = PresetManager::defaultValues();
    expect(!pm.isDirty(live) && pm.displayLabel(live) == "Init", "Init clean");
    live[0] = 18.0f;
    expect(pm.isDirty(live) && pm.displayLabel(live) == "Init *", "Init dirty shows *");

    // 5. Loading Factory preset resets missing params to declared defaults (never inheriting previous!)
    Values loaded {};
    expect(pm.selectFactoryProgram(1, loaded), "load Warm Tape");
    expect(std::abs(loaded[0] - 14.0f) < 1e-5f && loaded[1] == 0.0f && loaded[2] == 2.0f, "Warm Tape values");
    expect(!pm.isDirty(loaded) && pm.displayLabel(loaded) == "Warm Tape", "Factory clean");
    live = loaded;
    live[0] = 20.0f;
    expect(pm.isDirty(live) && pm.displayLabel(live) == "Warm Tape *", "Factory dirty shows *");

    // Loading Bypassed (which omits drive and mode) MUST reset drive=6.0 and mode=0.0, NOT keep 20.0/2.0!
    expect(pm.selectFactoryProgram(2, loaded), "load Bypassed");
    expect(std::abs(loaded[0] - 6.0f) < 1e-5f && loaded[1] == 1.0f && loaded[2] == 0.0f, "missing params default to declared defaults");

    // Save on Factory returns NeedsSaveAs
    expect(pm.saveCurrentUserPreset(loaded, &err) == SavePresetResult::NeedsSaveAs, "Save on Factory routes to Save As");

    // 6. Save As with category, overwrite guard, atomic write (no leftover .tmp.*), and dirty clear
    Values custom { 22.5f, 0.0f, 1.0f };
    expect(pm.saveUserPresetAs("My Crunch", "Bass/Heavy", custom, false, &err) == SavePresetResult::Saved, "Save As user preset");
    expect(!pm.isDirty(custom) && pm.displayLabel(custom) == "My Crunch", "User preset clean after Save As");
    expect(pm.canSaveInPlace() && pm.canRenameOrDeleteActive(), "User preset is writable");
    const auto savedFile = tmpRoot.getChildFile("Bass").getChildFile("Heavy").getChildFile("My Crunch.mudpreset");
    expect(savedFile.existsAsFile(), "Saved file exists in subfolder");
    expect(savedFile.getParentDirectory().findChildFiles(File::findFiles, false, "*.tmp.*").isEmpty(), "No leftover tmp files");

    // Overwrite guard
    expect(pm.saveUserPresetAs("My Crunch", "Bass/Heavy", custom, false, &err) == SavePresetResult::AlreadyExists, "Overwrite guard triggers");
    // Reject path traversal in name or category
    expect(pm.saveUserPresetAs("../evil", "", custom, true, &err) == SavePresetResult::InvalidName, "Reject traversal in name");
    expect(pm.saveUserPresetAs("Good", "../evil", custom, true, &err) == SavePresetResult::InvalidName, "Reject traversal in category");

    // User preset dirty tracking + in-place Save clears dirty
    custom[0] = 30.0f;
    expect(pm.isDirty(custom) && pm.displayLabel(custom) == "My Crunch *", "User preset dirty shows *");
    expect(pm.saveCurrentUserPreset(custom, &err) == SavePresetResult::Saved, "In-place Save succeeds");
    expect(!pm.isDirty(custom) && pm.displayLabel(custom) == "My Crunch", "Dirty cleared after in-place Save");

    // 7. Prev/Next across FULL catalog (Init + Factory + User)
    expect(pm.catalog().size() == 4, "Catalog has Init + 2 Factory + 1 User");
    expect(pm.stepPreset(1, loaded), "Step next from User wraps to Init");
    expect(pm.getActiveState().scope == PresetScope::Init && std::abs(loaded[0] - 6.0f) < 1e-5f, "Wrapped to Init");
    expect(pm.stepPreset(-1, loaded), "Step prev from Init wraps to User");
    expect(pm.getActiveState().scope == PresetScope::User && std::abs(loaded[0] - 30.0f) < 1e-5f, "Wrapped back to User");

    // 8. Rename User preset
    expect(pm.renameActiveUserPreset("Heavy Crunch", &err) == SavePresetResult::Saved, "Rename user preset");
    expect(!savedFile.existsAsFile(), "Old file removed after rename");
    const auto renamedFile = tmpRoot.getChildFile("Bass").getChildFile("Heavy").getChildFile("Heavy Crunch.mudpreset");
    expect(renamedFile.existsAsFile(), "Renamed file exists");
    expect(pm.getActiveState().name == "Heavy Crunch", "Active name updated after rename");

    // 9. Clipboard copy/paste round-trip + forward/backward + plugin code validation
    const auto clipJson = pm.exportToClipboardText(custom);
    expect(clipJson.contains("\"mud.preset\"") && clipJson.contains("\"Tprs\""), "Clipboard JSON canonical");
    Values pasted {};
    expect(pm.importFromJsonText(clipJson, pasted, &err), "Paste own preset succeeds");
    expect(std::abs(pasted[0] - 30.0f) < 1e-5f && pasted[2] == 1.0f, "Pasted values match");
    expect(pm.saveCurrentUserPreset(pasted, &err) == SavePresetResult::NeedsSaveAs, "Pasted preset routes Save to Save As");

    // Paste with unknown param + out-of-range clamping + missing param default
    const String partialPaste = R"({
      "format": "mud.preset", "version": 1,
      "plugin": { "code": "Tprs" },
      "meta": { "name": "Clamped" },
      "params": { "drive": 999.0, "unknown_future": 123 }
    })";
    expect(pm.importFromJsonText(partialPaste, pasted, &err), "Forward/backward paste succeeds");
    expect(pasted[0] == 36.0f && pasted[1] == 0.0f && pasted[2] == 0.0f, "Clamped & missing defaulted");

    // Reject wrong plugin code
    const String wrongPlugin = R"({
      "format": "mud.preset", "version": 1,
      "plugin": { "code": "Othr" },
      "meta": { "name": "Other" },
      "params": { "drive": 10.0 }
    })";
    expect(!pm.importFromJsonText(wrongPlugin, pasted, &err), "Reject mismatched plugin code");

    // 10. Delete User preset
    expect(pm.loadById(pm.getUserPresets()[0].id, loaded), "Re-select user preset");
    expect(pm.deleteActiveUserPreset(&err), "Delete user preset");
    expect(!renamedFile.existsAsFile() && pm.getUserPresets().empty(), "User preset removed from disk & catalog");

    // 11. Clean UTF-8 JSON DAW state round-trip (decoupled from .mudpreset files, ZERO legacy XML)
    expect(pm.selectFactoryProgram(1, loaded), "Load Warm Tape before DAW state");
    Values tweaked = loaded;
    tweaked[0] = 28.0f; // dirty relative to Warm Tape baseline (14.0)
    const String dawJson = pm.serializeDawState(tweaked, "{\"native\":{\"a\":[]}}", true, true, "");
    expect(dawJson.contains("\"mud.state\"") && dawJson.contains("\"Warm Tape\""), "Clean JSON DAW state");

    PresetManager pm2(factoryBundle, tmpRoot);
    Values restored {};
    String restoredSession, restoredSample;
    bool hasBypass = false, bypassVal = false;
    expect(pm2.deserializeDawState(dawJson, restored, restoredSession, hasBypass, bypassVal, restoredSample), "Deserialize DAW state");
    expect(std::abs(restored[0] - 28.0f) < 1e-5f && restored[2] == 2.0f, "Live params restored");
    expect(hasBypass && bypassVal, "auBypass restored");
    expect(pm2.displayLabel(restored) == "Warm Tape *", "Provenance & dirty baseline preserved across DAW reload");

    // 12. Guard against DAW setCurrentProgram(0) immediately after setStateInformation
    expect(pm2.shouldIgnoreHostProgramChange(0), "Spurious host setCurrentProgram(0) suppressed immediately after state restore");
    expect(!pm2.shouldIgnoreHostProgramChange(0), "Subsequent setCurrentProgram(0) allowed once consumed");

    // 13. Zero legacy: reject old XML MUDState blobs
    const String legacyXml = "<MUDState version=\"2\" product=\"1234\"/>";
    expect(!pm2.deserializeDawState(legacyXml, restored, restoredSession, hasBypass, bypassVal, restoredSample), "Legacy XML state rejected");

    std::cout << "ALL PresetManager C++ tests passed!" << std::endl;
    return 0;
}
