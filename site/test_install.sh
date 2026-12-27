#!/usr/bin/env bash
# Exercise the generated installer, including its real digest check, offline.
set -euo pipefail
root=$PWD
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
export HOME="$tmp/home" MUD_PREFIX="$tmp/test install" MUD_CACHE_DIR="$tmp/cache"
unset BLOOD_BIN MUD_ROOT MUD_NAGA MUD_JUCE_DIR MUD_TOOLS_DIR MUD_SDK_ARCHIVES
export BLOOD_CACHE_DIR="$tmp/ambient-blood-cache"
mkdir -p "$HOME"
version=$("$root/build/mud" --version)
sed -e "s|^base=.*|base=file://$tmp|" -e "s/--proto '=https'/--proto '=file'/" kits/install.sh > "$tmp/install.sh"
for archive in kits/*.zip kits/*.tar.gz; do
    if [[ -f $archive ]]; then ln -s "$root/$archive" "$tmp/"; fi
done
cd "$tmp"
mkdir -p "$MUD_PREFIX/bin"
touch "$MUD_PREFIX/bin/mud"
if sh install.sh; then echo 'Overwrote an unrelated binary'; exit 1; fi
rm "$MUD_PREFIX/bin/mud"
sh install.sh
sh install.sh
export PATH="$MUD_PREFIX/bin:$PATH"
test "$(mud --version)" = "$version"
kit="$MUD_PREFIX/share/mud/current"
cmp "$kit/skills/mud/SKILL.md" "$root/skills/mud/SKILL.md"
cmp "$kit/libexec/mud" "$root/build/mud"
"$kit/toolchain/blood" --version | grep -Fq "blood $(sh "$root/scripts/blood-version.sh") "
# Missing tools should produce specific fixes, without reporting optional auval.
mkdir "$tmp/minimal"
ln -s "$(command -v clang++)" "$tmp/minimal/clang++"
(
    export MUD_ROOT="$kit" BLOOD_BIN="$kit/toolchain/blood" PATH="$tmp/minimal"
    if "$kit/libexec/mud" doctor > missing.txt; then exit 1; else test "$?" = 1; fi
    if "$kit/libexec/mud" build "$kit/skills/mud/examples/gain.mud" 2> missing-build.txt; then exit 1; else test "$?" = 1; fi
    test ! -e out
)
for report in missing.txt missing-build.txt; do
    grep -Fq 'CMake 3.22' "$report"
    grep -Fq 'Ninja' "$report"
done
test "$(wc -l < missing.txt)" -eq 2
# Exercise an outdated PATH tool and the versioned per-user SDK layout.
local_sdk="$HOME/.local/share/mud/sdk"
mkdir -p "$local_sdk/cmake-local/bin" "$local_sdk/ninja-local"
if [[ ${MUD_TEST_NATIVE:-0} == 1 ]]; then
    ln -s "$(command -v cmake)" "$local_sdk/cmake-local/bin/cmake"
    ln -s "$(command -v ninja)" "$local_sdk/ninja-local/ninja"
else
    # Portable-only CI can test discovery without having a desktop toolchain.
    printf '%s\n' '#!/bin/sh' 'test "$1" = --version && echo "cmake version 3.22.0"' > "$local_sdk/cmake-local/bin/cmake"
    printf '%s\n' '#!/bin/sh' 'test "$1" = --version && echo 1.13.2' > "$local_sdk/ninja-local/ninja"
    chmod +x "$local_sdk/cmake-local/bin/cmake" "$local_sdk/ninja-local/ninja"
fi
printf '%s\n' '#!/bin/sh' 'echo "cmake version 3.16.0"' > "$tmp/minimal/cmake"
printf '%s\n' '#!/bin/sh' 'exit 1' > "$tmp/minimal/ninja"
chmod +x "$tmp/minimal/"{cmake,ninja}
test "$(PATH="$tmp/minimal:$PATH" mud doctor)" = "Ready to build desktop plugins."
test -z "$(mud doctor -q)"
python3 "$root/tests/terminal.py"
cmp "$kit/libexec/mud-naga" "$root/build/mud-naga"
test -s "$kit/NAGA-NOTICES.txt"
test -s "$kit/sdk/JUCE/LICENSE.md"
test -s "$kit/docs/licenses/AGPL-3.0.txt"
test -s "$kit/docs/licenses/GPL-3.0.txt"
test ! -e "$kit/host/Bootstrap.cmake"
mud doctor --json > doctor.json
grep -Fq '"juce_cached":true' doctor.json
grep -Fq '"validator_cached":true' doctor.json
# Check compact help, topic guides and usage errors in the installed kit.
test "$(mud)" = "$(mud --help)"
mud --help-all > commands.txt
check_command_help() {
    local help
    help=$(mud "$@" -h)
    test "$help" = "$(mud "$@" --help)"
    [[ $help == "usage: mud $*"*$'\nglobal: '* ]]
    grep -Fq "  mud $*" commands.txt
}
for verb in new check lint test build map show bench render generate audition analyze doctor lsp guide; do
    check_command_help "$verb"
done
check_command_help guide lang
for subcommand in waveform spectrogram harmonics response; do
    check_command_help analyze "$subcommand"
done
if grep -Eq '  mud (describe|ui|shader|validate|portable|bootstrap|serve|lang)( |$)' commands.txt; then exit 1; fi
mud build -h | grep -q -- '--validate'
mud build -h | grep -q -- '--portable'
if mud lang 2>usage.log; then exit 1; else test "$?" = 2; fi
if mud serve </dev/null 2>usage.log; then exit 1; else test "$?" = 2; fi
if mud bootstrap 2>usage.log; then exit 1; else test "$?" = 2; fi
if mud portable 2>usage.log; then exit 1; else test "$?" = 2; fi
if mud validate 2>usage.log; then exit 1; else test "$?" = 2; fi
if mud ui 2>usage.log; then exit 1; else test "$?" = 2; fi
if mud describe render 2>usage.log; then exit 1; else test "$?" = 2; fi
mud guide list --json > topics.json
for topic in lang project render analyze test perf ui build; do
    grep -q "\"name\":\"$topic\"" topics.json
    mud guide "$topic" > "$topic.guide"
    mud guide "$topic" --json > "$topic.json"
    grep -q "\"topic\":\"$topic\"" "$topic.json"
    test -s "$topic.guide"
done
grep -q 'mud guide analyze' "$kit/skills/mud/SKILL.md"
grep -q 'mud guide render' "$kit/skills/mud/SKILL.md"
for verb in generate render audition; do
    grep -q "mud $verb " render.guide
done
for subcommand in waveform spectrogram harmonics response; do
    grep -q "mud analyze $subcommand " analyze.guide
done
grep -q -- '--db=-85..-15' analyze.guide
grep -q -- '--at SEC:ID=VALUE' render.guide
if mud analyze spectrogram --bad-flag 2>usage.log; then exit 1; else test "$?" = 2; fi
grep -q '^usage: mud analyze spectrogram ' usage.log
if mud --json bench --bad-flag >usage.json; then exit 1; else test "$?" = 2; fi
grep -q '"usage":"usage: mud bench ' usage.json
# On a failed build the temporary source and compiler store must both disappear.
cat > test-compiler <<'SH'
#!/bin/sh
set -eu
if [ "$1" = --version ]; then echo "blood $TEST_VERSION"; exit 0; fi
test "$BLOOD_OFFLINE" = 1
test "$BLOOD_TOOLCHAIN" = local
test -z "${BLOOD_DB:-}"
test "$BLOOD_CACHE_DIR" = "$(dirname "$PWD")/cache"
if [ "$TEST_VERSION" != fail ]; then
    echo "$TEST_VERSION" >> "$HOME/compiles"
    exec "$REAL_BLOOD" "$@"
fi
mkdir -p "$BLOOD_CACHE_DIR/v1/ws"
echo "$BLOOD_CACHE_DIR" > "$HOME/failed-cache"
exit 1
SH
chmod +x test-compiler
if TEST_VERSION=fail BLOOD_DB="$tmp/foreign-db" BLOOD_BIN="$tmp/test-compiler" mud test "$kit/skills/mud/examples/delay.mud" 2>failure.log; then
    echo 'Expected compiler failure'; exit 1
fi
test -s "$HOME/failed-cache"
test ! -e "$(dirname "$(cat "$HOME/failed-cache")")"
# The same compiler path can point at a new toolchain after an upgrade.
(
    export BLOOD_BIN="$tmp/test-compiler" REAL_BLOOD="$kit/toolchain/blood"
    export MUD_CACHE_DIR="relative cache"
    for TEST_VERSION in before before after after; do
        export TEST_VERSION
        mud test "$kit/skills/mud/examples/gain.mud" > /dev/null
        mud build --portable "$kit/skills/mud/examples/gain.mud" -o cache-export > /dev/null
    done
    printf 'before\nbefore\nafter\nafter\n' | cmp - "$HOME/compiles"
    test -z "$(find "$MUD_CACHE_DIR" -maxdepth 1 -name '.kernel.*' -print -quit)"
)
# Exercise the project workflow printed by mud new.
mud new echo
(cd echo && test "$(mud check)" = "ok: check" && test "$(mud lint)" = "ok: lint" && mud test)
(
    cd echo
    if mud build --portable --validate 2>usage.log; then exit 1; else test "$?" = 2; fi
    grep -q -- "--portable.*--validate" usage.log
    test ! -e out/portable && test ! -e dist
    test "$(mud build --portable)" = 'exported portable project to out/portable'
    for file in libmud_kernel.a kernel.blood plugin.hpp metadata.json editor.json; do
        test -s "out/portable/generated/$file"
    done
    test ! -e dist && test ! -e out/build
    mud build --portable -o "custom export" --json > portable.json
    grep -Fq '"output":"custom export"' portable.json
    cmp out/portable/generated/libmud_kernel.a "custom export/generated/libmud_kernel.a"
    mud show --json | grep -q '"kernel_hash"'
    mud show trim | grep -q '^param trim: dB'
    test "$(mud show process)" = '5 | fn process(x) {
6 |     x * gain(trim)
7 | }'
    test "$(mud map --kind param | awk '{print $2}')" = trim
    test "$(mud map --kind state --json)" = '[]'
    if mud map --kind unknown; then echo 'Accepted invalid declaration kind'; exit 1; fi
    test "$(mud render)" = 'rendered echo -> out/render.wav'
    test -s out/render.wav
    mud analyze response -o response.svg
    grep -q 'Group delay (ms)' response.svg
    grep -q 'Phase (rad)' response.svg
    mud analyze response --amp 0.01 --hz 20..200 --hz 125,60.25 --db=-3..3 --set trim=-1 --channel right -o bass.svg --json > response.json
    grep -q 'Impulse -40.00 dBFS' bass.svg
    grep -q 'Time from reported latency (ms)' bass.svg
    mud analyze response --view impulse --time 0..0.01 -o attack.svg --json > attack.json
    grep -q 'viewBox="0 0 1800 1080"' attack.svg
    grep -q 'Impulse response' attack.svg
    if grep -q 'Group delay (ms)' attack.svg; then exit 1; fi
    grep -Fq '"end_s":0.01' attack.json
    mud analyze response --view delay --hz 20..500 -o delay.png
    test -s delay.png
    for field in '"hz":60.25' '"channel":"right"' '"min_hz":20' '"max_hz":200' '"min_db":-3' '"max_db":3' '"peak_offset_samples":0'; do
        grep -Fq "$field" response.json
    done
    for bad in '--hz=300..100' '--hz=25000' '--db=-1..-1' '--view=nope' '--time=-1..0' '--time=0..0.00001'; do
        if mud analyze response "$bad"; then exit 1; else test "$?" = 2; fi
    done
    mud analyze harmonics out/render.wav --plot harmonics.png
    mud analyze harmonics out/render.wav --time 0.1..0.4 --hz 0..11000 --db=-110..0 --json -o harmonics-detail.png > partials.json
    test -s harmonics-detail.png
    for field in '"order":10' '"hz":10000' '"dbc":0' '"thdn_db":' '"start_s":0.1' '"min_db":-110'; do
        grep -q "$field" partials.json
    done
    mud analyze spectrogram out/render.wav -o wet.png
    mud analyze spectrogram out/render.wav --time 0.1..0.2 --hz 100..4000 --db=-85..-15 --channel left --hop 64 --json -o detail.png > detail.json
    for field in '"start_s":0.1' '"end_s":0.2' '"min_hz":100' '"max_hz":4000' '"min_db":-85' '"max_db":-15' '"channel":"left"' '"rows":75'; do
        grep -q "$field" detail.json
    done
    test -s detail.png
    for bad in '--time=0.2..0.1' '--time=0..1000' '--hz=0..25000' '--db=-60..-60' '--db=oops'; do
        if mud analyze spectrogram out/render.wav "$bad"; then exit 1; else test "$?" = 2; fi
    done
    test -s response.svg
    test -s harmonics.png
    test -s wet.png
    mud bench --iterations 10 --json | grep -q '"iterations":10'
    test "$(mud generate sine --freq 440)" = 'generated sine -> out/signal.wav'
    test "$(mud render --input out/signal.wav --set trim=-6 -o wet.wav)" = 'rendered echo -> wet.wav'
    test -s wet.wav
    mud analyze waveform wet.wav --against out/signal.wav --time 0.1..0.11 -o pair.svg --json > pair.json
    grep -q 'Reference overview' pair.svg
    grep -Fq '"frames":480' pair.json
    grep -Fq '"peak_frame":' pair.json
    mud analyze waveform wet.wav --against out/signal.wav --view overlay --time 0..0.001 -o overlay.png
    test -s overlay.png
    mud analyze spectrogram wet.wav --against out/signal.wav --match matched.wav --difference residual.wav -o diff.png --json > cmp.json
    grep -Eq '"lufs_delta":-(5\.99|6\.0)' cmp.json
    grep -Eq '"correlation":(1|0\.999)' cmp.json
    for product in matched.wav residual.wav diff.png; do test -s "$product"; done
    mud analyze spectrogram wet.wav --against out/signal.wav --time 0.1..0.2 --db=-9..9 --difference short.wav -o short.png
    mud analyze spectrogram short.wav --hop 64 --json | grep -q '"rows":75'
    if mud analyze spectrogram wet.wav --match invalid.wav; then exit 1; fi
    if mud render --input wet.wav --signal demo; then echo 'Accepted two inputs'; exit 1; fi
    test "$(mud audition --input wet.wav -o ab)" = 'auditioned echo -> ab'
    for product in dry.wav wet.wav matched.wav diff.wav spectrum.png spectrogram.png report.json; do
        test -s "ab/$product"
    done
    mud render Sound.mud --json --out explicit.wav | grep -q '"cache_hit"'
    printf 'plugin Fault { code: "Falt" }\nfn process(x) { exp(1000 + x) }\n' > Fault.mud
    mud render Fault.mud --seconds 0.1 --quiet -o fault.wav >quiet.log 2>fault.log
    test ! -s quiet.log
    grep -Eq 'warning: [1-9][0-9]* DSP faults' fault.log
    mud render Fault.mud --seconds 0.1 --json -o fault.wav | grep -Eq '"faults":[1-9]'
)
printf 'plugin Modular { code: "Tmod" }\nuse "helpers.mud"\nfn process(x) { scale(x) }\n' > modular.mud
printf '// Helper\nfn scale(x) { if x > 0 { x } else { 0 } }\nfn next(x) { x }\n' > helpers.mud
test "$(mud show modular.mud scale)" = '2 | fn scale(x) { if x > 0 { x } else { 0 } }'
mud show modular.mud scale --json | grep -q '"source":"fn scale(x)'
mud map modular.mud --kind fn > functions.txt
grep -Fq 'helpers.mud:2' functions.txt
mud show "$kit/skills/mud/examples/spectral_gate.mud" process > spectral.txt
grep -Fq '| @spectral(' spectral.txt
if mud new echo; then echo 'Overwrote an existing project'; exit 1; fi
if mud new invalid --instrument --generator; then echo 'Accepted conflicting starters'; exit 1; fi
test ! -e invalid
mkdir keys
(cd keys && mud new --instrument && mud check)
mud new tone --generator
mud check tone/Sound.mud
# Create the two view inputs in the disposable install directory.
cp -R "$root/tests/fixtures" views
cat > events.mud <<'MUD'
plugin Events { code: "Tevt", view: "views/Callbacks.mudx" }
param mix = 0.5 in 0..1
fn process(x) { x * mix }
MUD
cat > shader.mud <<'MUD'
plugin Shader { code: "Tgpu", view: "views/Compute.mudx" }
param drive = 0.5 in 0..1
fn process(x) { x * drive }
MUD
example="$kit/skills/mud/examples/saturator.mud"
test "$(mud check events.mud shader.mud "$example")" = "ok: check"
mud build --portable events.mud --out "event export"
grep -q '"onClick":' "event export/generated/editor.json"
grep -q 'struct CanvasProgram' "event export/generated/plugin.hpp"
if grep -q 'CanvasProgram' "event export/generated/editor.json"; then exit 1; fi
mud build --portable shader.mud --out compute
grep -q '"type":"Shader"' compute/generated/editor.json
if mud shader "$root/tests/shaders/Graphics.wgsl" 2>usage.log; then exit 1; else test "$?" = 2; fi
grep -q "unrecognized subcommand 'shader'" usage.log
mud test "$kit/skills/mud/examples/delay.mud"
python3 "$root/tests/documentation.py" "$kit"
python3 "$root/tests/dsp.py" "$(command -v mud)"
mud build --portable "$kit/skills/mud/examples/gain.mud" --out export
test -s export/generated/libmud_kernel.a
test ! -e "$BLOOD_CACHE_DIR/v1/ws"
test -z "$(find "$MUD_CACHE_DIR" -maxdepth 1 -name '.kernel.*' -print -quit)"
test -s export/generated/editor.json
test ! -e export/generated/editor.html
grep -q '"editor_kind":"native"' export/generated/metadata.json
for archive in *.zip *.tar.gz; do
    if [[ -L $archive ]]; then rm "$archive"; echo broken > "$archive"; fi
done
if sh install.sh; then echo 'Accepted corrupt archive'; exit 1; fi
test "$(mud --version)" = "$version"
if [[ ${MUD_TEST_NATIVE:-0} == 1 ]]; then
    # Build with no project cache, using only the installed kit and system tools.
    test ! -e .tools
    export HTTPS_PROXY=http://127.0.0.1:1 HTTP_PROXY=http://127.0.0.1:1
    export https_proxy="$HTTPS_PROXY" http_proxy="$HTTP_PROXY" NO_PROXY= no_proxy=
    if [[ $(uname -s) == Linux ]]; then
        cmake -S "$kit/host" -B compute -G Ninja -DCMAKE_BUILD_TYPE=Release \
            -DMUD_JUCE="$kit/sdk/JUCE" -DMUD_SHADER_TEST="$root/tests/shaders/LayerTest.cpp" \
            -DMUD_SAMPLE_TEST="$root/tests/SampleSlot.cpp"
        cmake --build compute --target MUDShaderTest MUDSampleTest -j 3
        compute/MUDSampleTest
        compute/MUDShaderTest "$tmp/compute/generated/editor.json"
    fi
    PATH="$tmp/minimal:$PATH" mud build "$example" --out "native products" -j 3 --validate --json > build.json
    test ! -e .tools
    grep -Fq '"validated":true' build.json
    grep -Fq '"output":"native products"' build.json
    if [[ $(uname -s) == Darwin ]]; then
        cmake -S "$kit/host" -B out/build/Saturator -DMUD_SAMPLE_TEST="$root/tests/SampleSlot.cpp"
        cmake --build out/build/Saturator --target MUDSampleTest -j 3
        out/build/Saturator/MUDSampleTest
        test -x "native products/Saturator.component/Contents/MacOS/Saturator"
        test -x "native products/Saturator.app/Contents/MacOS/Saturator"
        for bundle in "native products/Saturator."{vst3,component,app}; do
            codesign --verify --strict "$bundle"
        done
    else
        test -x "native products/Saturator"
        test -s "native products/Saturator.vst3/Contents/"*-linux/Saturator.so
    fi
    # Reopen the relocated artifact directly. Rebuilding would replace it.
    probe_bundle() {
        case "$(uname -sm)" in
            Darwin*) "$kit/sdk/pluginval/pluginval.app/Contents/MacOS/pluginval" --strictness-level 5 --validate "$1" ;;
            "Linux aarch64"|"Linux arm64") "$kit/sdk/probe/mud-probe" "$1" Saturator ;;
            *) "$kit/sdk/pluginval/pluginval" --strictness-level 5 --validate "$1" ;;
        esac
    }
    mkdir scanned
    mv "native products/Saturator.vst3" scanned/
    probe_bundle "$tmp/scanned/Saturator.vst3"
    mkdir -p invalid/Saturator.vst3
    if probe_bundle "$tmp/invalid/Saturator.vst3" > invalid.log 2>&1; then
        echo "Validation accepted an empty VST3 bundle"
        exit 1
    fi
fi
