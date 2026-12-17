#!/bin/sh
# Run the production offscreen pass with Mesa's software Vulkan driver.
# A separate portable JUCE editor check is described in docs/WGSL.md.
set -eu
cd "$(dirname "$0")/../.."
mud=${1:-./mud}
temp=$(mktemp -d "${TMPDIR:-/tmp}/mud-vulkan.XXXXXX")
trap 'rm -rf "$temp"' EXIT
"$mud" portable verification/wgsl/UniformProbe.mud --out "$temp/probe"
"$mud" portable examples/Prism.mud --out "$temp/prism"
cp verification/wgsl/vulkan.cpp verification/wgsl/vulkan.py "$temp"
(cd "$temp" && python3 vulkan.py --fixtures)
"$mud" portable "$temp/Feedback.mud" --out "$temp/feedback"
(cd "$temp" && python3 vulkan.py probe prism feedback)
docker run --rm -v "$temp:/work" -w /work debian:bookworm-slim sh -ec '
    apt-get update -qq
    DEBIAN_FRONTEND=noninteractive apt-get install -qq --no-install-recommends \
        g++ libvulkan-dev mesa-vulkan-drivers vulkan-validationlayers spirv-tools >/dev/null
    for file in *.spv; do spirv-val --target-env vulkan1.1 "$file"; done
    g++ -std=c++17 -Iprism/host vulkan.cpp -lvulkan -o /tmp/check
    export VK_ICD_FILENAMES=$(echo /usr/share/vulkan/icd.d/lvp_icd.*.json)
    export VK_INSTANCE_LAYERS=VK_LAYER_KHRONOS_validation
    export VK_LAYER_ENABLES=VK_VALIDATION_FEATURE_ENABLE_SYNCHRONIZATION_VALIDATION_EXT
    /tmp/check > result 2>&1 || { cat result; exit 1; }
    cat result
    ! grep -E "Validation Error|VUID-" result
'
if [ "$#" -ge 2 ]; then cp "$temp/Prism.bgra" "$2"; fi
