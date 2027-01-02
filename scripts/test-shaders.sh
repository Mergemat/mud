#!/bin/sh
# The platform compiler and spirv-val are test oracles only.
set -eu
root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd -P)
naga=${MUD_NAGA:-"$root/build/mud-naga"}
tmp=$(mktemp -d "${TMPDIR:-/tmp}/mud-shaders.XXXXXXXX")
trap 'rm -rf "$tmp"' EXIT

json_str() {
    case "$1" in
        *\\*|*\"*) printf '"%s"' "$(printf '%s' "$1" | sed 's/\\/\\\\/g; s/"/\\"/g')" ;;
        *) printf '"%s"' "$1" ;;
    esac
}

check=""
readback=""
if [ "$(uname)" = Darwin ]; then
    mkdir -p "$root/build"
    check="$root/build/check-shader"
    if [ ! -x "$check" ] || [ "$root/host/CheckShader.mm" -nt "$check" ] || [ "$root/host/NativeShader.hpp" -nt "$check" ]; then
        check_tmp="$check.$$"
        clang++ -std=c++17 -framework Metal -framework Foundation \
            "$root/host/CheckShader.mm" -o "$check_tmp"
        mv -f "$check_tmp" "$check"
    fi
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
    if [ -n "$check" ]; then
        readback="$root/build/shader-readback"
        if [ ! -x "$readback" ] || [ "$root/tests/shaders/Readback.mm" -nt "$readback" ]; then
            readback_tmp="$readback.$$"
            clang++ -std=c++17 -fobjc-arc -framework Metal -framework Foundation \
                "$root/tests/shaders/Readback.mm" -o "$readback_tmp"
            mv -f "$readback_tmp" "$readback"
        fi
    fi
fi

# Compile all shaders to Metal and binary SPIR-V in a single mud-naga batch invocation.
batch="$tmp/batch.json"
printf '[' > "$batch"
sep=""
idx=0
for shader do
    echo "Checking $shader"
    idx=$((idx + 1))
    name=$(basename "$shader" .wgsl)
    metal_out="$tmp/s$idx.metal"
    spv_out="$tmp/s$idx.spv"
    src_json=$(json_str "$shader")
    metal_json=$(json_str "$metal_out")
    spv_json=$(json_str "$spv_out")

    if [ "$fixtures" = true ] && [ "$name" = Workgroup ]; then
        printf '%s{"target":"metal","entry":"main","constants":"3=16","source_path":%s,"metal_out":%s}' \
            "$sep" "$src_json" "$metal_json" >> "$batch"
    else
        printf '%s{"target":"metal","source_path":%s,"metal_out":%s}' \
            "$sep" "$src_json" "$metal_json" >> "$batch"
    fi
    sep=","
    printf '%s{"target":"spv","source_path":%s,"spv_out":%s}' \
        "$sep" "$src_json" "$spv_json" >> "$batch"
done

if [ "$fixtures" = true ]; then
    bounds_json=$(json_str "$root/tests/shaders/Bounds.wgsl")
    fixed_json=$(json_str "$tmp/fixed.spv")
    printf '%s{"target":"spv","entry":"main","constants":"width=12,large=true","source_path":%s,"spv_out":%s}' \
        "$sep" "$bounds_json" "$fixed_json" >> "$batch"
fi
printf ']\n' >> "$batch"

"$naga" batch < "$batch" > "$tmp/batch.out"

i=0
spv_list="$tmp/spv-list.nul"
: > "$spv_list"
for shader do
    i=$((i + 1))
    test -s "$tmp/s$i.metal"
    printf '%s\0' "$tmp/s$i.spv" >> "$spv_list"
done
if [ "$fixtures" = true ]; then
    printf '%s\0' "$tmp/fixed.spv" >> "$spv_list"
fi

# Validate all Metal modules in one batched CheckShader invocation sharing one MTLDevice.
if [ -n "$check" ] && [ "$idx" -gt 0 ]; then
    i=0
    while [ "$i" -lt "$idx" ]; do
        i=$((i + 1))
        set -- "$@" "$tmp/s$i.metal"
    done
    # Shift off the original shader arguments so "$@" holds only the .metal paths.
    shift "$idx"
    "$check" --module "$@"
fi

# Run all Metal GPU readback checks in one batched Readback invocation.
if [ -n "$readback" ]; then
    set --
    i=0
    for shader in "$root"/tests/shaders/*.wgsl; do
        i=$((i + 1))
        name=$(basename "$shader" .wgsl)
        case "$name" in
            Workgroup|Pointers|Views|Arithmetic)
                set -- "$@" "$name" "$tmp/s$i.metal"
                ;;
        esac
    done
    if [ "$#" -gt 0 ]; then
        "$readback" "$@"
    fi
fi

# Validate all generated binary SPIR-V modules with spirv-val.
xargs -0 -n 1 -P 4 spirv-val --target-env vulkan1.1 < "$spv_list"

if [ "$fixtures" = true ]; then
    if "$naga" spv 0 main 3=-1 < "$root/tests/shaders/Workgroup.wgsl" >"$tmp/invalid.out" 2>"$tmp/rejection"; then
        echo "Unsigned override accepted a negative value" >&2
        exit 1
    fi
    grep -q "doesn't fit in destination" "$tmp/rejection"
    test ! -s "$tmp/invalid.out"
    for shader in "$root"/tests/shaders/unsupported/*.wgsl; do
        if "$naga" spv 0 < "$shader" >"$tmp/rejected.out" 2>"$tmp/rejection"; then
            echo "Naga now accepts $shader. Move it into the positive fixtures." >&2
            exit 1
        fi
        grep -Eq '^[0-9]+[[:space:]][0-9]+[[:space:]]' "$tmp/rejection"
        test ! -s "$tmp/rejected.out"
    done
fi
