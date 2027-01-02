#!/bin/sh
# The entire subshell must arrive before a piped download can run.
(
set -eu
version=@@VERSION@@
base=https://github.com/@@REPO@@/releases/download/v$version
case "$(uname -s)-$(uname -m)" in
    Darwin-arm64)
        xcode-select -p >/dev/null 2>&1 || { echo 'Run xcode-select --install first.' >&2; exit 1; }
        asset=MUD-CLI.zip
        ;;
    Linux-x86_64) asset=MUD-CLI-linux-x64.tar.gz ;;
    Linux-aarch64) asset=MUD-CLI-linux-arm64.tar.gz ;;
    *) echo 'MUD requires Apple Silicon macOS or Linux x64/arm64.' >&2; exit 1 ;;
esac
hash=$(awk -v name="$asset" '$2 == name { print $1 }' <<'CHECKSUMS'
@@CHECKSUMS@@
CHECKSUMS
)
[ "${#hash}" = 64 ] || { echo "Missing checksum for $asset" >&2; exit 1; }

prefix=${MUD_PREFIX:-"$HOME/.local"}
mkdir -p "$prefix/bin" "$prefix/share/mud/versions"
prefix=$(CDPATH='' cd -- "$prefix" && pwd -P)
root=$prefix/share/mud
bin=$prefix/bin/mud
if [ -L "$bin" ]; then
    case "$(readlink "$bin")" in
        "$root/current/bin/mud"|../share/mud/current/bin/mud) ;;
        *) echo "Refusing to replace unrelated symlink $bin" >&2; exit 1 ;;
    esac
elif [ -e "$bin" ]; then
    echo "Refusing to replace $bin" >&2; exit 1
fi
if [ -e "$root/current" ] && [ ! -L "$root/current" ]; then
    echo "Refusing to replace $root/current" >&2; exit 1
fi

tmp=$(mktemp -d "$root/.install.XXXXXXXX")
trap 'rm -rf "$tmp"' EXIT
trap 'exit 1' INT TERM HUP
echo "Downloading MUD ${version} with the CLAP/VST3 SDK and validator..."
curl -fsSL --retry 3 --proto '=https' --proto-redir '=https' "$base/$asset" -o "$tmp/$asset"
cd "$tmp"
case "$asset" in
    *.zip)
        printf '%s  %s\n' "$hash" "$asset" | shasum -a 256 -c -
        ditto -xk "$asset" .
        ;;
    *.tar.gz)
        printf '%s  %s\n' "$hash" "$asset" | sha256sum -c -
        tar -xzf "$asset"
        ;;
esac
[ "$(MUD/bin/mud --version)" = "$version" ]
[ -s MUD/skills/mud/SKILL.md ]
[ -s MUD/sdk/clap/include/clap/clap.h ]
[ -s MUD/sdk/clap-wrapper/CMakeLists.txt ]
case "$asset" in
    MUD-CLI.zip) [ -x MUD/sdk/pluginval/pluginval.app/Contents/MacOS/pluginval ] ;;
    MUD-CLI-linux-x64.tar.gz) [ -x MUD/sdk/pluginval/pluginval ] ;;
    MUD-CLI-linux-arm64.tar.gz) true ;;
esac
MUD/toolchain/blood --version
# Switch only after verifying the entire kit. Leave previous installs intact.
dest=versions/$version-$hash
if [ ! -d "$root/$dest" ]; then
    mv MUD "$root/$dest"
fi
[ "$("$root/$dest/bin/mud" --version)" = "$version" ]
ln -s "$dest" current
case "$(uname -s)" in
    Darwin) mv -fh current "$root/current" ;;
    Linux) mv -Tf current "$root/current" ;;
esac
if [ ! -L "$bin" ]; then ln -s "$root/current/bin/mud" "$bin"; fi
echo "Installed MUD $version at $bin"
echo "Agent skill: $root/current/skills/mud/SKILL.md"
case ":$PATH:" in
    *":$prefix/bin:"*) ;;
    *) printf 'Add the install directory to PATH with\n  export PATH="%s/bin:$PATH"\n' "$prefix" ;;
esac
)
