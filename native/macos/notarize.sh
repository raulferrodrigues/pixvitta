#!/bin/bash
# Has Apple notarize the DMG that package.sh has just made with an identity, so
# macOS opens the app without a warning. It takes the Apple account in APPLE_ID,
# APPLE_APP_SPECIFIC_PASSWORD and APPLE_TEAM_ID. Don't give that to package.sh: a
# build runs code from everything the app is made of. It changes the DMG, so
# appcast.sh comes after it.
set -euo pipefail
cd "$(dirname "$0")"

version=$(plutil -extract CFBundleShortVersionString raw -o - build/Pixvitta.app/Contents/Info.plist)
dmg=build/Pixvitta-$version-arm64.dmg
# Takes a few minutes. Stapling fails if Apple turned the DMG down;
# `xcrun notarytool log <id>` says why.
xcrun notarytool submit "$dmg" --wait --timeout 30m --apple-id "$APPLE_ID" \
    --password "$APPLE_APP_SPECIFIC_PASSWORD" --team-id "$APPLE_TEAM_ID"
xcrun stapler staple "$dmg"
echo "Notarized $PWD/$dmg"
