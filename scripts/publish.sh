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
Build native audio plugins in Blood with your coding agent. The kit includes the
`mud` CLI, the pinned Blood compiler, the bundled `mud` Blood DSP, CLAP, and UI
libraries (`lib/`), `mud-naga` (WGSL → Metal/SPIR-V), the MUD agent skill,
examples, MIT `clap` + `clap-wrapper`, and the VST3 validator. Build CLAP, VST3,
and standalone plugins on Windows x64, Linux x64 or arm64, and macOS on Apple
Silicon. macOS also builds Audio Units (AUv2).

```sh
curl -fsSL https://mud.omarov.sh/install.sh | sh
```

Windows x64 users can extract `MUD-CLI-windows-x64.zip` and run `MUD\bin\mud.cmd guide`.

The desktop plugin host is MIT-licensed (`clap` + `clap-wrapper` + `mud_plugin` + `mud_ui`).
[Tracktion pluginval 1.0.4 source and build instructions](https://github.com/Tracktion/pluginval/tree/v1.0.4) are available with `git clone --recursive --branch v1.0.4 https://github.com/Tracktion/pluginval.git`.
All platforms include `mud-clap-probe` for CLAP smoke validation.

[Website](https://mud.omarov.sh/) · [Agent skill](https://github.com/Mergemat/mud/blob/HEAD/skills/mud/SKILL.md)
NOTES
gh release create "$tag" --repo "$repo" --verify-tag --latest --title "MUD $tag" \
    --notes-file notes.md MUD-CLI.zip MUD-CLI-windows-x64.zip MUD-CLI-linux-{arm64,x64}.tar.gz install.sh release.json SHA256SUMS
