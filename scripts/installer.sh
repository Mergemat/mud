#!/usr/bin/env bash
# Embed the tested archive digests. Run once per test kit and once with all kits.
set -euo pipefail
tag=$1
repo=$2
[[ $tag =~ ^v[0-9]+\.[0-9]+\.[0-9]+$ && $repo =~ ^[a-zA-Z0-9_.-]+/[a-zA-Z0-9_.-]+$ ]]
cat kits/MUD-CLI*.sha256 > kits/SHA256SUMS
(cd kits && shasum -a 256 -c SHA256SUMS)
sed -e "s/@@VERSION@@/${tag#v}/" -e "s|@@REPO@@|$repo|" \
    -e '/@@CHECKSUMS@@/r kits/SHA256SUMS' -e '/@@CHECKSUMS@@/d' site/install.sh > kits/install.sh
sh -n kits/install.sh
if [[ -f kits/MUD-CLI.zip ]]; then
    archive=$(awk '$2=="MUD-CLI.zip" {print $1}' kits/SHA256SUMS)
    binary=$(cat kits/binary.sha256)
    [[ $archive =~ ^[a-f0-9]{64}$ && $binary =~ ^[a-f0-9]{64}$ ]]
    cat > kits/release.json <<META
{
  "version": "${tag#v}",
  "target": "aarch64-apple-darwin",
  "sha256": "$archive",
  "binary_sha256": "$binary"
}
META
    (cd kits && shasum -a 256 install.sh release.json >> SHA256SUMS)
fi
