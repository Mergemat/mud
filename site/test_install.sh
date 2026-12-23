#!/bin/sh
# Exercise the default local site build without touching the installed MUD.
set -eu
cd "$(dirname "$0")/.."
root=$PWD
site=${1:-"$root/dist/site"}
site=$(cd "$site" && pwd -P)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
trap 'exit 1' INT TERM HUP
export MUD_PREFIX="$tmp/test install"
# Fail even if a subprocess tries Python or Rust tooling and silently falls back.
mkdir "$tmp/guard"
cat > "$tmp/guard/python3" <<'SH'
#!/bin/sh
echo "$0" >> "$MUD_FORBIDDEN_LOG"
exit 84
SH
chmod +x "$tmp/guard/python3"
for name in python pip pip3 cargo rustc; do ln -s python3 "$tmp/guard/$name"; done
export MUD_FORBIDDEN_LOG="$tmp/unexpected-tool"
export PATH="$tmp/guard:$PATH"
unset MUD_ROOT
case "$(grep '^url=' "$site/install.sh")" in
    *file://*) ;;
    *) echo 'Rebuild the site without --url before this local test.' >&2; exit 1 ;;
esac
cd "$tmp"
(
    unset MUD_PREFIX MUD_CACHE MUD_TOOLS_DIR
    export HOME="$tmp/empty home"
    mkdir "$HOME"
    sh "$site/install.sh" > install.log
    grep -Fx "Bundled MUD skill at $HOME/.local/share/mud/current/skills/mud" install.log
    grep -F "Copy or symlink" install.log | grep -F "run mud guide"
    sh "$site/install.sh"
    test -L "$HOME/.local/bin/mud"
    test ! -e "$HOME/.agents"
    test ! -e "$HOME/.config/opencode"
    test ! -e "$HOME/.claude"
    cmp "$HOME/.local/share/mud/current/skills/mud/SKILL.md" "$root/skills/mud/SKILL.md"
    "$HOME/.local/bin/mud" search --docs "Callback timing" | grep -q 'workload'
    "$HOME/.local/bin/mud" describe bench --full | grep -q 'deadline_misses'
)
sh "$site/install.sh"
cmp "$MUD_PREFIX/bin/mud" "$root/target/release/mud"
version=$(plutil -extract version raw -o - "$site/release.json")
test "$("$MUD_PREFIX/bin/mud" --version)" = "mud $version"
test "$(plutil -extract target raw -o - "$site/release.json")" = aarch64-apple-darwin
test "$(plutil -extract sha256 raw -o - "$site/release.json")" = "$(shasum -a 256 "$site/MUD-CLI.zip" | cut -d' ' -f1)"
test "$(plutil -extract binary_sha256 raw -o - "$site/release.json")" = "$(shasum -a 256 "$MUD_PREFIX/bin/mud" | cut -d' ' -f1)"
"$MUD_PREFIX/bin/mud" update --help | grep -q -- '--check'
sh "$site/install.sh"
export PATH="$MUD_PREFIX/bin:$PATH"
mud init Glow
cd Glow
test ! -e AGENTS.md
test ! -e .agents
cmp "$MUD_PREFIX/skills/mud/SKILL.md" "$root/skills/mud/SKILL.md"
for page in "$site"/*.md; do test ! -e "$page"; done
mud check Sound.mud
mud search reverb | grep -q 'mud analyze decay'
mud render Sound.mud --signal impulse --seconds 1 --out room.wav
mud analyze decay room.wav --rt60 --fields rt60.left.frame,rt60.right.frame >/dev/null
test ! -e "$site/docs.html"
sed '/^    process/,$d' Sound.mud > edited.mud
echo '    oversample 4;' >> edited.mud
awk '/^```mud$/ {block=1; next} /^```$/ && block {exit} block' "$MUD_PREFIX/skills/mud/references/start.md" >> edited.mud
echo '}' >> edited.mud
mv edited.mud Sound.mud
if test "${MUD_TEST_NATIVE:-0}" = 1; then
    mud build Sound.mud
    mud validate Sound.mud --editor
fi
mud test Sound.mud
mud render audition Sound.mud --out out/first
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
test ! -e "$MUD_FORBIDDEN_LOG"
echo 'Install, reinstall, tutorial, collision and checksum checks passed.'
