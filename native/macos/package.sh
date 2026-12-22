#!/bin/bash
# Builds the stable app and puts it in `build/Pixvitta-<version>-arm64.dmg`.
# PIXVITTA_VERSION, PIXVITTA_FEED, PIXVITTA_KEY and PIXVITTA_IDENTITY work as in
# build.sh. With an identity, and an Apple account in APPLE_ID,
# APPLE_APP_SPECIFIC_PASSWORD and APPLE_TEAM_ID, Apple notarizes the DMG, so
# macOS opens the app without a warning. appcast.sh then tells installed apps of
# it.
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
if [ -n "${PIXVITTA_IDENTITY:-}" ]; then
    codesign --force --timestamp --sign "$PIXVITTA_IDENTITY" "$dmg"
    if [ -n "${APPLE_ID:-}" ]; then
        # Takes a few minutes. Stapling fails if Apple turned the DMG down;
        # `xcrun notarytool log <id>` says why.
        xcrun notarytool submit "$dmg" --wait --timeout 30m --apple-id "$APPLE_ID" \
            --password "$APPLE_APP_SPECIFIC_PASSWORD" --team-id "$APPLE_TEAM_ID"
        xcrun stapler staple "$dmg"
    fi
fi
echo "Built $PWD/$dmg"
