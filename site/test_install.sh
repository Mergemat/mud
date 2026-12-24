#!/usr/bin/env bash
# Exercise the generated installer, including its real digest check, offline.
set -euo pipefail
root=$PWD
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
export HOME="$tmp/home" MUD_PREFIX="$tmp/test install" MUD_CACHE_DIR="$tmp/cache"
unset BLOOD_BIN MUD_ROOT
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
mud test "$kit/skills/mud/examples/delay.mud"
mud portable "$kit/skills/mud/examples/gain.mud" --out export
test -s export/generated/libmud_kernel.a
for archive in *.zip *.tar.gz; do
    if [[ -L $archive ]]; then rm "$archive"; echo broken > "$archive"; fi
done
if sh install.sh; then echo 'Accepted corrupt archive'; exit 1; fi
test "$(mud --version)" = "$version"
if [[ ${MUD_TEST_NATIVE:-0} == 1 ]]; then
    mud bootstrap
    mud build "$root/tests/plugins/Orbit.mud" --out dist -j 4
    test -x dist/Orbit.component/Contents/MacOS/Orbit
    test -x dist/Orbit.app/Contents/MacOS/Orbit
    test -x .tools/pluginval.app/Contents/MacOS/pluginval
    mud validate "$root/tests/plugins/Orbit.mud" --dist dist
fi
