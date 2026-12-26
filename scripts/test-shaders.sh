#!/bin/sh
# The platform compiler and spirv-val are test oracles only.
set -eu
root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd -P)
naga=${MUD_NAGA:-"$root/build/mud-naga"}
tmp=$(mktemp -d "${TMPDIR:-/tmp}/mud-shaders.XXXXXXXX")
trap 'rm -rf "$tmp"' EXIT

# Standalone fixtures use zero layer lines. The helper writes hex SPIR-V
# words on the first line, followed by any generated Metal source.
compile_spirv() {
    "$naga" spv 0 "${2:-}" "${3:-}" < "$1" > "$tmp/words" || return 1
    node -e 'const hex = require("node:fs").readFileSync(0, "utf8").trim();
        process.stdout.write(Buffer.from(hex, "hex").swap32())' < "$tmp/words"
}

if [ "$(uname)" = Darwin ]; then
    clang++ -std=c++17 -framework Metal -framework Foundation \
        "$root/host/CheckShader.mm" -o "$tmp/check"
else
    echo "Skipping Metal validation on $(uname)" >&2
fi
if ! command -v spirv-val >/dev/null; then
    echo "Install SPIRV-Tools to run the Vulkan validation tests" >&2
    exit 1
fi
fixtures=false
if [ "$#" -eq 0 ]; then
    fixtures=true
    set -- "$root"/tests/shaders/*.wgsl
    if [ -x "$tmp/check" ]; then
        clang++ -std=c++17 -fobjc-arc -framework Metal -framework Foundation \
            "$root/tests/shaders/Readback.mm" -o "$tmp/readback"
    fi
fi
for shader do
    echo "Checking $shader"
    name=$(basename "$shader" .wgsl)
    if [ "$fixtures" = true ] && [ "$name" = Workgroup ]; then
        "$naga" metal 0 main 3=16 < "$shader" > "$tmp/translated"
    else
        "$naga" metal 0 < "$shader" > "$tmp/translated"
    fi
    sed '1d' "$tmp/translated" > "$tmp/module.metal"
    test -s "$tmp/module.metal"
    if [ -x "$tmp/check" ]; then "$tmp/check" --module "$tmp/module.metal"; fi
    if [ -x "$tmp/readback" ]; then
        case "$name" in
            Workgroup|Pointers|Views|Arithmetic) "$tmp/readback" "$name" "$tmp/module.metal" ;;
        esac
    fi
    compile_spirv "$shader" > "$tmp/module.spv"
    spirv-val --target-env vulkan1.1 "$tmp/module.spv"
done

if [ "$fixtures" = true ]; then
    compile_spirv "$root/tests/shaders/Bounds.wgsl" main width=12,large=true > "$tmp/fixed.spv"
    spirv-val --target-env vulkan1.1 "$tmp/fixed.spv"
    if compile_spirv "$root/tests/shaders/Workgroup.wgsl" main 3=-1 >"$tmp/invalid.spv" 2>"$tmp/rejection"; then
        echo "Unsigned override accepted a negative value" >&2
        exit 1
    fi
    grep -q "doesn't fit in destination" "$tmp/rejection"
    for shader in "$root"/tests/shaders/unsupported/*.wgsl; do
        if compile_spirv "$shader" >"$tmp/rejected.spv" 2>"$tmp/rejection"; then
            echo "Naga now accepts $shader. Move it into the positive fixtures." >&2
            exit 1
        fi
        grep -Eq '^[0-9]+[[:space:]][0-9]+[[:space:]]' "$tmp/rejection"
        test ! -s "$tmp/rejected.spv"
    done
fi
