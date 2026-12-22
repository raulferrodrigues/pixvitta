#!/bin/bash
# Writes `build/appcast.xml`, which tells installed apps of the version that
# package.sh has just put in a DMG. Both files belong to its release. It signs
# the DMG with the private key in SPARKLE_PRIVATE_KEY. Don't give that to
# package.sh: a build runs code from everything the app is made of.
#
#   PIXVITTA_DOWNLOADS  where the DMG will be, if not in its release
set -euo pipefail
cd "$(dirname "$0")"

info() { plutil -extract "$1" raw -o - build/Pixvitta.app/Contents/Info.plist; }
appcast=build/appcast.xml
rm -f $appcast
if ! info SUPublicEDKey > /dev/null; then
    echo "The app has no key for updates, so it won't look for any."
    exit 0
fi
if [ -z "${SPARKLE_PRIVATE_KEY:-}" ]; then
    echo "The app looks for updates, but there is no SPARKLE_PRIVATE_KEY to sign them with." >&2
    exit 1
fi

version=$(info CFBundleShortVersionString)
updates=build/updates
rm -rf $updates && mkdir $updates
cp "build/Pixvitta-$version-arm64.dmg" $updates/
.build/artifacts/sparkle/Sparkle/bin/generate_appcast --ed-key-file - \
    --download-url-prefix "${PIXVITTA_DOWNLOADS:-https://github.com/raulferrodrigues/pixvitta/releases/download/v$version/}" \
    -o $appcast $updates <<< "$SPARKLE_PRIVATE_KEY"
rm -rf $updates
# It only warns about a key that isn't the one the app trusts.
if ! grep -q sparkle:edSignature= $appcast; then
    rm $appcast
    echo "The update isn't signed: SPARKLE_PRIVATE_KEY doesn't belong to the key in the app." >&2
    exit 1
fi
echo "Built $PWD/$appcast"
