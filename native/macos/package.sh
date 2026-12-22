#!/bin/bash
# Builds the stable app and puts it in `build/Pixvitta-<version>-arm64.dmg`.
# PIXVITTA_VERSION, PIXVITTA_FEED and PIXVITTA_KEY work as in build.sh. With
# the private key in SPARKLE_PRIVATE_KEY it also writes `build/appcast.xml`, which
# tells installed apps of this version. Both files belong to its release.
set -euo pipefail
cd "$(dirname "$0")"

PIXVITTA_FLAVOR=stable ./build.sh
app=build/Pixvitta.app
codesign --verify --deep --strict "$app"
version=$(plutil -extract CFBundleShortVersionString raw -o - "$app/Contents/Info.plist")

# To the system, the disk is the app next to a link to where it goes.
disk=build/disk
rm -rf $disk && mkdir $disk
cp -R "$app" $disk/
ln -s /Applications $disk/Applications
dmg=build/Pixvitta-$version-arm64.dmg
hdiutil create -volname "Pixvitta $version" -srcfolder $disk -fs APFS -format ULMO -ov -quiet "$dmg"
rm -rf $disk
echo "Built $PWD/$dmg"

[ -n "${SPARKLE_PRIVATE_KEY:-}" ] || exit 0
updates=build/updates
rm -rf $updates && mkdir $updates
cp "$dmg" $updates/
.build/artifacts/sparkle/Sparkle/bin/generate_appcast --ed-key-file - \
    --download-url-prefix "${PIXVITTA_DOWNLOADS:-https://github.com/raulferrodrigues/pixvitta/releases/download/v$version/}" \
    -o build/appcast.xml $updates <<< "$SPARKLE_PRIVATE_KEY"
rm -rf $updates
echo "Built $PWD/build/appcast.xml"
