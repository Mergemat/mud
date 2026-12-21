#!/bin/bash
# Package a trusted local build for direct distribution. No signing keys
# or Apple credentials are stored in the project or passed to the build.
set -euo pipefail
if [[ $# -lt 4 || $1 != 'Developer ID Application: '* || ! $2 || $3 != *.dmg ]]; then
    echo 'usage: scripts/notarize.sh "Developer ID Application: …" KEYCHAIN_PROFILE OUT.dmg BUNDLE…' >&2
    exit 2
fi
identity=$1
profile=$2
dest=$3
shift 3
[[ $dest = /* ]] || dest="$PWD/$dest"
[[ ! -e $dest && ! -L $dest ]] || { echo "Output already exists" >&2; exit 1; }
# Keep staging and publication on the same filesystem, even on external disks.
work=$(mktemp -d "$(dirname "$dest")/.mud-notary.XXXXXXXX")
trap 'rm -rf "$work"' EXIT
mkdir "$work/files"
cat > "$work/app.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
  <key>com.apple.security.device.audio-input</key><true/>
</dict></plist>
PLIST
for bundle in "$@"; do
    [[ $bundle = /* ]] || bundle="$PWD/$bundle"
    staged="$work/files/$(basename "$bundle")"
    [[ ! -L $bundle && -f $bundle/Contents/Resources/MUD.json && ! -e $staged ]] ||
        { echo "Expected unique MUD bundles, got $bundle" >&2; exit 1; }
    case $bundle in
        *.app) options=(--entitlements "$work/app.plist");;
        *.component|*.vst3|*.clap) options=();;
        *) echo "Unsupported package $bundle" >&2; exit 1;;
    esac
    codesign --verify --strict "$bundle"
    ditto "$bundle" "$staged"
    codesign --force --sign "$identity" --options runtime --timestamp \
        ${options[@]+"${options[@]}"} "$staged"
    codesign --verify --deep --strict "$staged"
done
image="$work/release.dmg"
hdiutil create -fs HFS+ -format UDZO -volname "$(basename "$dest" .dmg)" -srcfolder "$work/files" "$image"
codesign --sign "$identity" --timestamp "$image"
xcrun notarytool submit "$image" --keychain-profile "$profile" --wait --output-format plist > "$work/result.plist"
if [[ $(plutil -extract status raw "$work/result.plist") != Accepted ]]; then
    plutil -p "$work/result.plist" >&2
    exit 1
fi
xcrun stapler staple "$image"
xcrun stapler validate "$image"
codesign --verify --strict "$image"
ln "$image" "$dest"
