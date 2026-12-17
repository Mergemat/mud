#!/bin/sh
# Exercise the default local site build without touching the installed MUD.
set -eu
cd "$(dirname "$0")/.."
root=$PWD
site="$root/dist/site"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
trap 'exit 1' INT TERM HUP
export MUD_PREFIX="$tmp/test install"
url=$(python3 -c 'import pathlib,sys; print(pathlib.Path(sys.argv[1]).as_uri())' "$site/install.sh")
case "$(grep '^url=' "$site/install.sh")" in
    *file://*) ;;
    *) echo 'Rebuild the site without --url before this local test.' >&2; exit 1 ;;
esac
cd "$tmp"
curl -fsSL "$url" | sh
cmp "$MUD_PREFIX/bin/mud" "$root/target/release/mud"
curl -fsSL "$url" | sh
export PATH="$MUD_PREFIX/bin:$PATH"
mud init Glow
cd Glow
test -s .agents/skills/mud/SKILL.md
mud check Glow.mud
python3 - "$root/site/start.md" <<'PY'
from pathlib import Path
import sys
block = Path(sys.argv[1]).read_text().split('```mud\n')[1].split('```')[0]
p = Path('Glow.mud')
p.write_text(p.read_text().split('    process')[0]+'    oversample 4;\n'+block+'}\n')
PY
mud test Glow.mud
mud audition Glow.mud --out out/first
mud web Glow.mud --out Glow.html
test -s Glow.html
mud new View.html
sed -i '' '1a\
    view "View.html";
' Glow.mud
mud snapshot Glow.mud --out Glow.png
test -s Glow.png
cd "$tmp"
printf 'local executable\n' > "$MUD_PREFIX/bin/mud"
if sh "$site/install.sh" > collision.log 2>&1; then exit 1; fi
grep -q 'Another executable' collision.log
test "$(cat "$MUD_PREFIX/bin/mud")" = 'local executable'
printf 'broken archive' > broken.zip
sed "s|^url=.*|url=file://$tmp/broken.zip|" "$site/install.sh" > broken.sh
if sh broken.sh > checksum.log 2>&1; then exit 1; fi
grep -q 'FAILED' checksum.log
echo 'Install, reinstall, tutorial, collision and checksum checks passed.'
