#!/usr/bin/env bash
# Exercise the generated installer, including its real digest check, offline.
set -euo pipefail
root=$PWD
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
export HOME="$tmp/home" MUD_PREFIX="$tmp/test install" MUD_CACHE_DIR="$tmp/cache"
unset BLOOD_BIN MUD_ROOT MUD_NAGA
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
cmp "$kit/libexec/mud-naga" "$root/build/mud-naga"
test -s "$kit/NAGA-NOTICES.txt"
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
mud check events.mud shader.mud "$example"
mud portable events.mud --out "event export"
grep -q '"onClick":' "event export/generated/editor.json"
grep -q 'struct CanvasProgram' "event export/generated/plugin.hpp"
if grep -q 'CanvasProgram' "event export/generated/editor.json"; then exit 1; fi
mud ui shader.mud
test -s out/editor.json
if mud ui "$example" --out page.html; then echo "Expected a native scene"; exit 1; fi
mud shader "$root/tests/shaders/Graphics.wgsl" --out "compiled shader.spv"
test -s "compiled shader.spv"
mud test "$kit/skills/mud/examples/delay.mud"
mud portable "$kit/skills/mud/examples/gain.mud" --out export
test -s export/generated/libmud_kernel.a
test -s export/generated/editor.json
test ! -e export/generated/editor.html
grep -q '"editor_kind":"native"' export/generated/metadata.json
for archive in *.zip *.tar.gz; do
    if [[ -L $archive ]]; then rm "$archive"; echo broken > "$archive"; fi
done
if sh install.sh; then echo 'Accepted corrupt archive'; exit 1; fi
test "$(mud --version)" = "$version"
if [[ ${MUD_TEST_NATIVE:-0} == 1 ]]; then
    mud bootstrap
    if [[ $(uname -s) == Linux ]]; then
        mud portable shader.mud --out compute
        cmake -S "$kit/host" -B compute -G Ninja -DCMAKE_BUILD_TYPE=Release \
            -DMUD_JUCE="$tmp/.tools/JUCE" -DMUD_SHADER_TEST="$root/tests/shaders/LayerTest.cpp" \
            -DMUD_SAMPLE_TEST="$root/tests/SampleSlot.cpp"
        cmake --build compute --target MUDShaderTest MUDSampleTest -j 3
        compute/MUDSampleTest
        compute/MUDShaderTest "$tmp/out/editor.json"
    fi
    mud build "$example" --out "native products" -j 3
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
    mkdir scanned
    mv "native products/Saturator.vst3" scanned/
    mud validate "$example" --dist scanned
    mkdir -p invalid/Saturator.vst3
    if mud validate "$example" --dist invalid > invalid.log 2>&1; then
        echo "Validation accepted an empty VST3 bundle"
        exit 1
    fi
fi
