#!/usr/bin/env bash
set -euo pipefail
tag=$1
repo=$2
for archive in MUD-CLI.zip MUD-CLI-windows-x64.zip MUD-CLI-linux-{arm64,x64}.tar.gz; do
    test -s "kits/$archive"
    test -s "kits/$archive.sha256"
done
scripts/installer.sh "$tag" "$repo"
cd kits
sha256sum --check SHA256SUMS
test "$(jq -r .version release.json)" = "${tag#v}"
cat > notes.md <<'NOTES'
Build audio plugins with your coding agent. The CLI includes the Blood compiler,
the MUD agent skill and examples. Build VST3 plugins and standalone apps on
Windows x64, Linux x64 or arm64, and macOS on Apple Silicon. macOS also builds Audio Units.

```sh
curl -fsSL https://mud.omarov.sh/install.sh | sh
```

Windows x64 users can extract `MUD-CLI-windows-x64.zip` and run `MUD\bin\mud.cmd guide`.

[Website](https://mud.omarov.sh/) · [Agent skill](https://github.com/Mergemat/mud/blob/HEAD/skills/mud/SKILL.md)
NOTES
gh release create "$tag" --repo "$repo" --verify-tag --latest --title "MUD $tag" \
    --notes-file notes.md MUD-CLI.zip MUD-CLI-windows-x64.zip MUD-CLI-linux-{arm64,x64}.tar.gz install.sh release.json SHA256SUMS
