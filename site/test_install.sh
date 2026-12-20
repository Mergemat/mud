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
test ! -e AGENTS.md
test ! -e .agents
cmp "$MUD_PREFIX/share/doc/mud/SKILL.md" "$site/SKILL.md"
mud check Sound.mud
mud guide book --json --full | cmp - "$site/guide.json"
mud guide meter | cmp - "$site/guide/meter.md"
python3 - <<'PY'
from pathlib import Path
import subprocess
topic = subprocess.check_output(["mud","guide","make-a-processor"],text=True)
block = topic.split('```mud\n')[1].split('```')[0]
p = Path('Sound.mud')
p.write_text(p.read_text().split('    process')[0]+'    oversample 4;\n'+block+'}\n')
PY
mud test Sound.mud
mud audition Sound.mud --out out/first
mud web Sound.mud --out Glow.html
test -s Glow.html
test -s View.mudx
test -s mud.toml
mud snapshot Sound.mud --out Glow.png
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
