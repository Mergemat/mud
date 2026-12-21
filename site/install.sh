#!/bin/sh
# Install in user space. Run in a subshell so a truncated pipe cannot start an install.
(
set -eu
if [ "$(uname -s)" != Darwin ] || [ "$(uname -m)" != arm64 ]; then
    echo "This MUD build needs an Apple Silicon Mac and a native Terminal." >&2
    exit 1
fi
if ! xcode-select -p >/dev/null 2>&1; then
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
if [ -n "${MUD_PREFIX:-}" ]; then
    "$tmp/MUD/bin/mud" self-install --prefix "$prefix"
else
    "$tmp/MUD/bin/mud" self-install
fi
"$prefix/bin/mud" --version
case ":$PATH:" in
    *":$prefix/bin:"*) ;;
    *) printf 'Add the install directory to PATH with\n  export PATH="%s/bin:$PATH"\n' "$prefix" ;;
esac
)
