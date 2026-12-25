#!/bin/sh
# The platform compiler and spirv-val are test oracles only.
set -eu
root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd -P)
mud=${MUD_BIN:-"$root/mud"}
tmp=$(mktemp -d "${TMPDIR:-/tmp}/mud-shaders.XXXXXXXX")
trap 'rm -rf "$tmp"' EXIT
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
        "$mud" shader "$shader" --entry main --constants 3=16 --out "$tmp/module.metal"
    else
        "$mud" shader "$shader" --out "$tmp/module.metal"
    fi
    if [ -x "$tmp/check" ]; then "$tmp/check" --module "$tmp/module.metal"; fi
    if [ -x "$tmp/readback" ]; then
        case "$name" in
            Workgroup|Pointers|Views|Arithmetic) "$tmp/readback" "$name" "$tmp/module.metal" ;;
        esac
    fi
    "$mud" shader "$shader" --out "$tmp/module.spv"
    spirv-val --target-env vulkan1.1 "$tmp/module.spv"
done

if [ "$fixtures" = true ]; then
    "$mud" shader "$root/tests/shaders/Bounds.wgsl" --entry main \
        --constants width=12,large=true --out "$tmp/fixed.spv"
    spirv-val --target-env vulkan1.1 "$tmp/fixed.spv"
    if "$mud" shader "$root/tests/shaders/Workgroup.wgsl" --entry main \
        --constants 3=-1 --out "$tmp/invalid.spv" >"$tmp/rejection" 2>&1; then
        echo "Unsigned override accepted a negative value" >&2
        exit 1
    fi
    grep -q "doesn't fit in destination" "$tmp/rejection"
    for shader in "$root"/tests/shaders/unsupported/*.wgsl; do
        if "$mud" shader "$shader" --out "$tmp/rejected.spv" >"$tmp/rejection" 2>&1; then
            echo "Naga now accepts $shader. Move it into the positive fixtures." >&2
            exit 1
        fi
        grep -q "WGSL:" "$tmp/rejection"
        test ! -e "$tmp/rejected.spv"
    done
fi
