#!/usr/bin/env bash
# Exercise the generated installer (or a staged kit via MUD_KIT_DIR), offline.
set -euo pipefail
root=$PWD
scope=${MUD_TEST_SCOPE:-full}
case "$scope" in
    full|native) ;;
    *) echo "Unsupported MUD_TEST_SCOPE: $scope (expected full or native)" >&2; exit 2 ;;
esac
staged_kit=""
if [[ -n ${MUD_KIT_DIR:-} ]]; then
    staged_kit=$(CDPATH='' cd -- "$MUD_KIT_DIR" && pwd -P)
fi
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
export HOME="$tmp/home" MUD_PREFIX="$tmp/test install" MUD_CACHE_DIR="$tmp/cache"
unset BLOOD_BIN MUD_ROOT MUD_NAGA MUD_CLAP_SDK_DIR MUD_CLAP_WRAPPER_DIR MUD_TOOLS_DIR MUD_SDK_ARCHIVES
export BLOOD_CACHE_DIR="$tmp/ambient-blood-cache"
mkdir -p "$HOME"
version=$("$root/build/mud" --version)
if [[ -z $staged_kit ]]; then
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
    kit="$MUD_PREFIX/share/mud/current"
else
    cd "$tmp"
    test -x "$staged_kit/bin/mud"
    export PATH="$staged_kit/bin:$PATH"
    kit="$staged_kit"
fi
test "$(mud --version)" = "$version"
cmp "$kit/skills/mud/SKILL.md" "$root/skills/mud/SKILL.md"
cmp "$kit/libexec/mud" "$root/build/mud"
test -s "$kit/lib/mud/package.blood"
"$kit/toolchain/blood" --version | grep -Fq "blood $(sh "$root/scripts/blood-version.sh") "
# Missing tools should produce specific fixes, without reporting optional auval.
mkdir "$tmp/minimal"
ln -s "$(command -v clang++)" "$tmp/minimal/clang++"
(
    export MUD_ROOT="$kit" BLOOD_BIN="$kit/toolchain/blood" PATH="$tmp/minimal"
    if "$kit/libexec/mud" doctor > missing.txt; then exit 1; else test "$?" = 1; fi
    if "$kit/libexec/mud" build "$kit/skills/mud/examples/gain.blood" 2> missing-build.txt; then exit 1; else test "$?" = 1; fi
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
cmp "$kit/libexec/mud-naga" "$root/build/mud-naga"
test -s "$kit/NAGA-NOTICES.txt"
test -s "$kit/sdk/clap/include/clap/clap.h"
test -s "$kit/sdk/clap-wrapper/CMakeLists.txt"
test -s "$kit/docs/licenses/GPL-3.0.txt"
test ! -e "$kit/host/Bootstrap.cmake"
mud doctor --json > doctor.json
grep -Fq '"clap_sdk_cached":true' doctor.json
grep -Fq '"clap_wrapper_cached":true' doctor.json
grep -Fq '"validator_cached":true' doctor.json
example="$kit/skills/mud/examples/saturator.blood"
if [[ $scope == full ]]; then
python3 "$root/tests/terminal.py" "$(command -v mud)"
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
for verb in new check lint test build show bench render generate audition analyze doctor guide; do
    check_command_help "$verb"
done
for subcommand in waveform spectrogram harmonics response; do
    check_command_help analyze "$subcommand"
done
if grep -Eq '  mud (describe|ui|shader|validate|portable|bootstrap|serve|lang|map|lsp)( |$)' commands.txt; then exit 1; fi
mud build -h | grep -q -- '--validate'
mud build -h | grep -q -- '--portable'
if mud lang 2>usage.log; then exit 1; else test "$?" = 2; fi
if mud serve </dev/null 2>usage.log; then exit 1; else test "$?" = 2; fi
if mud bootstrap 2>usage.log; then exit 1; else test "$?" = 2; fi
if mud portable 2>usage.log; then exit 1; else test "$?" = 2; fi
if mud validate 2>usage.log; then exit 1; else test "$?" = 2; fi
if mud ui 2>usage.log; then exit 1; else test "$?" = 2; fi
if mud map 2>usage.log; then exit 1; else test "$?" = 2; fi
if mud lsp 2>usage.log; then exit 1; else test "$?" = 2; fi
if mud describe render 2>usage.log; then exit 1; else test "$?" = 2; fi
mud guide list --json > topics.json
for topic in overview dsp params ui testing perf; do
    grep -q "\"$topic\"" topics.json
    mud guide "$topic" > "$topic.guide"
    mud guide "$topic" --json > "$topic.json"
    grep -q "\"topic\":\"$topic\"" "$topic.json"
    test -s "$topic.guide"
done
if mud analyze spectrogram --bad-flag 2>usage.log; then exit 1; else test "$?" = 2; fi
grep -q '^usage: mud analyze spectrogram ' usage.log
if mud --json bench --bad-flag >usage.json; then exit 1; else test "$?" = 2; fi
grep -q '"usage":"usage: mud bench ' usage.json
# On a failed build the temporary staged artifact must not be published into cache/bin.
cat > test-compiler <<'SH'
#!/bin/sh
set -eu
if [ "$1" = --version ]; then echo "blood $TEST_VERSION"; exit 0; fi
test "$BLOOD_OFFLINE" = 1
test "$BLOOD_TOOLCHAIN" = local
test -z "${BLOOD_DB:-}"
case "$BLOOD_CACHE_DIR" in
    */blood) ;;
    *) echo "Unexpected BLOOD_CACHE_DIR: $BLOOD_CACHE_DIR" >&2; exit 1 ;;
esac
if [ "$TEST_VERSION" != fail ]; then
    echo "$TEST_VERSION" >> "$HOME/compiles"
    exec "$REAL_BLOOD" "$@"
fi
echo "$BLOOD_CACHE_DIR" > "$HOME/failed-cache"
exit 1
SH
chmod +x test-compiler
if TEST_VERSION=fail BLOOD_DB="$tmp/foreign-db" BLOOD_BIN="$tmp/test-compiler" mud test "$kit/skills/mud/examples/delay.blood" 2>failure.log; then
    echo 'Expected compiler failure'; exit 1
fi
test -s "$HOME/failed-cache"
test -z "$(find "$MUD_CACHE_DIR/bin" -name '*.tmp.*' 2>/dev/null || true)"
# The same compiler path can point at a new toolchain after an upgrade.
(
    export BLOOD_BIN="$tmp/test-compiler" REAL_BLOOD="$kit/toolchain/blood"
    export MUD_CACHE_DIR="relative cache"
    for TEST_VERSION in before before after after; do
        export TEST_VERSION
        if [ "$TEST_VERSION" = after ]; then
            printf '# bumped\n' >> "$tmp/test-compiler"
        fi
        mud test "$kit/skills/mud/examples/gain.blood" > /dev/null
        mud build --portable "$kit/skills/mud/examples/gain.blood" -o cache-export > /dev/null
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
    for file in libmud_kernel.a presets.json metadata.json editor.json; do
        test -s "out/portable/generated/$file"
    done
    test ! -e dist && test ! -e out/build
    mud build --portable -o "custom export" --json > portable.json
    grep -Fq '"output":"custom export"' portable.json
    cmp out/portable/generated/libmud_kernel.a "custom export/generated/libmud_kernel.a"
    mud show --json | grep -q '"kernel_hash"'
    mud show trim | grep -q 'trim'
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
    mud render src/plugin.blood --json --out explicit.wav | grep -q '"cache_hit"'
    cat > Fault.blood <<'BLOOD'
namespace plugin

pub struct Fault {}

impl mud.Plugin for Fault {
    fn spec() -> mud.PluginSpec { mud.PluginSpec { name: "Fault", code: "Falt" } }
    fn new() -> Fault { Fault {} }
    fn prepare(mut _p: Fault, _rate: f64) {}
    fn reset(mut _p: Fault) {}
    fn process(mut _p: Fault, mut ctx: mud.Frame) {
        let y = std.f64.exp(1000.0 + ctx.left)
        ctx.left = y
        ctx.right = y
    }
}
BLOOD
    mud render Fault.blood --seconds 0.1 --quiet -o fault.wav >quiet.log 2>fault.log
    test ! -s quiet.log
    grep -Eq 'warning: [1-9][0-9]* DSP faults' fault.log
    mud render Fault.blood --seconds 0.1 --json -o fault.wav | grep -Eq '"faults":[1-9]'
)
if mud new echo; then echo 'Overwrote an existing project'; exit 1; fi
if mud new invalid --instrument --generator; then echo 'Accepted conflicting starters'; exit 1; fi
test ! -e invalid
mkdir keys
(cd keys && mud new --instrument && mud check)
mud new tone --generator
mud check tone/src/plugin.blood
# Exercise WGSL compute + multi-pass shader compilation via mud.View.
cp -R "$root/tests/fixtures" views
cat > shader.blood <<'BLOOD'
namespace plugin

pub struct Shader {}

impl mud.Plugin for Shader {
    fn spec() -> mud.PluginSpec {
        mud.PluginSpec {
            name: "Shader",
            code: "Tgpu",
            params: [mud.Param.float("drive", 0.5, 0.0, 1.0)],
        }
    }
    fn new() -> Shader { Shader {} }
    fn prepare(mut _p: Shader, _rate: f64) {}
    fn reset(mut _p: Shader) {}
    fn process(mut _p: Shader, mut ctx: mud.Frame) {
        let d = ctx.param(0)
        ctx.left *= d
        ctx.right *= d
    }
}

pub fn view() -> mud.View {
    let v = mud.View.new(320, 120, mud.ViewOpts { background: "#0c141f" })
    v.shader("views/Field.wgsl", 0.0, 0.0, 320.0, 120.0, mud.ShaderOpts {
        passes: 8u64,
        constants: "lanes=8",
        inputs: [
            mud.ShaderInput { kind: "Texture", name: "hot", src: "views/Red.png" },
            mud.ShaderInput { kind: "Texture", name: "cold", src: "views/Blue.png" },
            mud.ShaderInput { kind: "Uniform", name: "palette", value: "params.drive, 0.25, 0.5, 1" },
            mud.ShaderInput { kind: "Buffer", name: "bins", bytes: 32u64 },
            mud.ShaderInput { kind: "Compute", name: "fill", x: 1u64 },
            mud.ShaderInput { kind: "Compute", name: "scaleBins", x: 1u64 },
        ],
    })
    v
}
BLOOD
test "$(mud check shader.blood "$example")" = "ok: check"
mud build --portable shader.blood --out compute
grep -q '"type":"Shader"' compute/generated/editor.json
if mud shader "$root/tests/shaders/Graphics.wgsl" 2>usage.log; then exit 1; else test "$?" = 2; fi
grep -q "unrecognized subcommand 'shader'" usage.log
mud test "$kit/skills/mud/examples/delay.blood"
python3 "$root/tests/documentation.py" "$kit"
python3 "$root/tests/dsp.py" "$(command -v mud)"
fi
mud build --portable "$kit/skills/mud/examples/gain.blood" --out export
test -s export/generated/libmud_kernel.a
test ! -e "$BLOOD_CACHE_DIR/v1/ws"
test -z "$(find "$MUD_CACHE_DIR" -maxdepth 1 -name '.kernel.*' -print -quit)"
test -s export/generated/editor.json
test ! -e export/generated/editor.html
grep -q '"editor_kind":"blood"' export/generated/metadata.json
if [[ -z $staged_kit ]]; then
    for archive in *.zip *.tar.gz; do
        if [[ -L $archive ]]; then rm "$archive"; echo broken > "$archive"; fi
    done
    if sh install.sh; then echo 'Accepted corrupt archive'; exit 1; fi
    test "$(mud --version)" = "$version"
fi
if [[ ${MUD_TEST_NATIVE:-0} == 1 ]]; then
    # Build with no project cache, using only the installed kit and system tools.
    test ! -e .tools
    if [[ -n ${CMAKE_BUILD_PARALLEL_LEVEL:-} ]]; then
        build_jobs=$CMAKE_BUILD_PARALLEL_LEVEL
    elif [[ $(uname -s) == Darwin ]]; then
        build_jobs=$(sysctl -n hw.ncpu)
    else
        build_jobs=$(nproc)
    fi
    export HTTPS_PROXY=http://127.0.0.1:1 HTTP_PROXY=http://127.0.0.1:1
    export https_proxy="$HTTPS_PROXY" http_proxy="$HTTP_PROXY" NO_PROXY= no_proxy=
    if ! PATH="$tmp/minimal:$PATH" mud build "$example" --out "native products" -j "$build_jobs" --json > build.json; then
        echo "=== mud build failed; build.json ===" >&2
        cat build.json >&2 || true
        ls -laR "native products" >&2 || true
        exit 1
    fi
    test ! -e .tools
    if ! grep -Fq '"output":"native products"' build.json; then
        echo "=== unexpected build.json ===" >&2
        cat build.json >&2 || true
        exit 1
    fi
    if [[ $(uname -s) == Darwin ]]; then
        test -x "native products/Saturator.clap/Contents/MacOS/Saturator"
        test -x "native products/Saturator.component/Contents/MacOS/Saturator"
        test -x "native products/Saturator.app/Contents/MacOS/Saturator"
        for bundle in "native products/Saturator."{clap,vst3,component,app}; do
            codesign --verify --strict "$bundle"
        done
    else
        if ! test -s "native products/Saturator.clap" || ! test -s "native products/Saturator.vst3/Contents/"*-linux/Saturator.so; then
            echo "=== missing expected Linux artifacts ===" >&2
            ls -laR "native products" >&2 || true
            exit 1
        fi
    fi
    # Validate relocated bundles once without rebuilding them.
    mkdir scanned invalid
    mv "native products/Saturator.clap" scanned/
    "out/build/Saturator/mud-clap-probe" "$tmp/scanned/Saturator.clap"
    touch invalid/Saturator.clap
    if "out/build/Saturator/mud-clap-probe" "$tmp/invalid/Saturator.clap" > invalid.log 2>&1; then
        echo "Validation accepted an invalid CLAP plugin"
        exit 1
    fi
    case "$(uname -sm)" in
        "Linux aarch64"|"Linux arm64") ;;
        *)
            probe_bundle() {
                case "$(uname -sm)" in
                    Darwin*) "$kit/sdk/pluginval/pluginval.app/Contents/MacOS/pluginval" --strictness-level 5 --validate "$1" ;;
                    *) "$kit/sdk/pluginval/pluginval" --strictness-level 5 --validate "$1" ;;
                esac
            }
            mv "native products/Saturator.vst3" scanned/
            probe_bundle "$tmp/scanned/Saturator.vst3"
            mkdir -p invalid/Saturator.vst3
            if probe_bundle "$tmp/invalid/Saturator.vst3" > invalid.log 2>&1; then
                echo "Validation accepted an empty VST3 bundle"
                exit 1
            fi
            ;;
    esac
fi
