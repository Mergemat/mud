#!/usr/bin/env bash
# Run from a clean checkout after building and testing build/mud and build/mud-naga.
set -euo pipefail
version=$(build/mud --version)
[[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ && "v$version" == "$1" ]] ||
    { echo "Expected tag v$version, got $1" >&2; exit 1; }
case "$(uname -s)-$(uname -m)" in
    Darwin-arm64) asset=MUD-CLI.zip; codesign --verify --strict build/mud build/mud-naga ;;
    Linux-x86_64) asset=MUD-CLI-linux-x64.tar.gz ;;
    Linux-aarch64) asset=MUD-CLI-linux-arm64.tar.gz ;;
    *) echo "Unsupported build machine" >&2; exit 1 ;;
esac
if [[ -n ${MUD_STAGE_DIR:-} ]]; then
    mkdir -p "$MUD_STAGE_DIR"
    stage=$(CDPATH='' cd -- "$MUD_STAGE_DIR" && pwd -P)
    rm -rf "$stage/MUD"
else
    stage=$(mktemp -d)
    trap 'rm -rf "$stage"' EXIT
fi
kit="$stage/MUD"
mkdir -p "$kit/bin" "$kit/libexec" "$kit/lib" "$kit/skills"
install -m 755 scripts/mud-launcher.sh "$kit/bin/mud"
install -m 755 build/mud "$kit/libexec/mud"
install -m 755 build/mud-naga "$kit/libexec/mud-naga"
node scripts/naga-notices.mjs "$kit/NAGA-NOTICES.txt"
cp -R pkg/mud "$kit/lib/mud"
cp -R pkg/mud_core "$kit/lib/mud_core"
cp -R pkg/mud_plugin "$kit/lib/mud_plugin"
cp -R pkg/mud_ui "$kit/lib/mud_ui"
rm -f "$kit/lib/mud/src/"*_tests.blood "$kit/lib/mud_core/src/"*_tests.blood "$kit/lib/mud_plugin/src/"*_tests.blood "$kit/lib/mud_ui/src/"*_tests.blood
cp -R host docs LICENSE "$kit/"
cmake "-DMUD_SDK=$kit/sdk" -P scripts/desktop-sdk.cmake
cp -R skills/mud "$kit/skills/"
# The DSP compiler is needed at runtime, including its std-store and notices.
compiler=$(sh scripts/blood-version.sh)
cp -Rp "$HOME/.blood/toolchains/v$compiler/" "$kit/toolchain"
"$kit/toolchain/blood" --version
if [[ -n ${MUD_STAGE_DIR:-} ]]; then
    exit 0
fi
mkdir -p kits
out=$PWD/kits
if [[ $asset == *.zip ]]; then
    ditto -c -k --norsrc --keepParent "$kit" "$out/$asset"
    shasum -a 256 build/mud | cut -d' ' -f1 > "$out/binary.sha256"
else
    tar -C "$stage" -czf "$out/$asset" MUD
fi
(cd "$out" && shasum -a 256 "$asset" > "$asset.sha256")
