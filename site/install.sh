#!/bin/sh
# Install in user space. Run in a subshell so a truncated pipe cannot start an install.
(
set -eu
if [ "$(uname -s)" != Darwin ] || [ "$(uname -m)" != arm64 ]; then
    echo "This MUD build needs an Apple Silicon Mac and a native Terminal." >&2
    exit 1
fi
if ! xcode-select -p >/dev/null 2>&1 || ! command -v python3 >/dev/null; then
    echo "Install Apple's command line tools with xcode-select --install and try again." >&2
    exit 1
fi
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
trap 'exit 1' INT TERM HUP
prefix=${MUD_PREFIX:-"$HOME/.local"}
url=@@URL@@
printf 'Downloading MUD for Apple Silicon…\n'
curl -fsSL --proto '=https,file' --proto-redir '=https' "$url" -o "$tmp/kit.zip"
(cd "$tmp" && printf '%s  kit.zip\n' '@@HASH@@' | shasum -a 256 -c -)
ditto -xk "$tmp/kit.zip" "$tmp"
mkdir -p "$tmp/MUD/target/release"
mv "$tmp/MUD/bin/mud" "$tmp/MUD/target/release/mud"
mv "$tmp/MUD/share/doc/mud" "$tmp/MUD/guide"
python3 -I "$tmp/MUD/scripts/install.py" --portable --built --prefix "$prefix"
printf 'Installed MUD. Run mud guide skill for agent setup or mud init Glow for a new plugin.\n'
case ":$PATH:" in
    *":$prefix/bin:"*) ;;
    *) printf 'Add the install directory to PATH with\n  export PATH="%s/bin:$PATH"\n' "$prefix" ;;
esac
)
