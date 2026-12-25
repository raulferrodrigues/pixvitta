#!/bin/bash
# Builds the core and the app, and makes `build/Pixvitta Dev.app`. These change
# what is built:
#
#   PIXVITTA_FLAVOR   dev, or stable for `build/Pixvitta.app`, which is the
#                     same app to the system as the Electron one
#   PIXVITTA_VERSION  the version, if not the one in package.json
#   PIXVITTA_FEED     where a stable app looks for updates, if not at the
#                     latest release
#   PIXVITTA_KEY      the public key they are signed with, if not the one in
#                     update-key.txt. Without either it doesn't look for any
#   PIXVITTA_IDENTITY the certificate in the keychain to sign with, such as
#                     "Developer ID Application". Without it the app is ad-hoc
#                     signed. Another Mac warns about it either way, until
#                     notarize.sh had its DMG notarized
set -euo pipefail
cd "$(dirname "$0")"

flavor=${PIXVITTA_FLAVOR:-dev}
version=${PIXVITTA_VERSION:-$(plutil -extract version raw -o - ../../package.json)}
case $flavor in
stable) name=Pixvitta id=com.raulrodrigues.pixvitta ;;
dev) name="Pixvitta Dev" id=com.raulrodrigues.pixvitta.next ;;
*) echo "PIXVITTA_FLAVOR is \"$flavor\", not stable or dev." >&2; exit 1 ;;
esac

# cargo reads the settings a Mac needs from .cargo/config.toml there.
flags=$PWD/build/core-system-libs.txt
mkdir -p build
[ -f "$flags" ] || touch ../core/build.rs # writes the list only when it runs
(cd ../core && PIXVITTA_CORE_SYSTEM_LIBS=$flags PIXVITTA_VERSION=$version cargo build --release)

# The core's static library, then the system's part, as the core lists it.
link=(-Xlinker -rpath -Xlinker @executable_path/../Frameworks
      -Xlinker "$PWD/../core/target/release/libpixvitta_core.a" -Xlinker -lc++)
for flag in $(cat "$flags"); do link+=(-Xlinker "$flag"); done
# SwiftPM doesn't know about the core, so it wouldn't link a new one.
if [ ../core/target/release/libpixvitta_core.a -nt .build/release/Pixvitta ]; then rm -f .build/release/Pixvitta; fi
swift build -c release --product Pixvitta "${link[@]}"

app="build/$name.app"
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp Info.plist "$app/Contents/"
set_info() { plutil -replace "$1" -string "$2" "$app/Contents/Info.plist"; }
set_info CFBundleIdentifier "$id"
set_info CFBundleName "$name"
set_info CFBundleShortVersionString "$version"
set_info CFBundleVersion "$version"
set_info PixvittaFlavor "$flavor"
key=${PIXVITTA_KEY:-$(cat update-key.txt 2> /dev/null || true)}
if [ $flavor = stable ] && [ -n "$key" ]; then
    set_info SUPublicEDKey "$key"
    set_info SUFeedURL "${PIXVITTA_FEED:-https://github.com/raulferrodrigues/pixvitta/releases/latest/download/appcast.xml}"
fi
cp .build/release/Pixvitta "$app/Contents/MacOS/"
mkdir "$app/Contents/Frameworks"
cp -R .build/release/Sparkle.framework "$app/Contents/Frameworks/"
if [ $flavor = stable ]; then
    cp ../../build/icon.icns "$app/Contents/Resources/"
    # Only this one is given to others, and it has to carry them.
    python3 ../licenses.py "$app/Contents/Resources/Licenses.txt" aarch64-apple-darwin \
        --also Sparkle .build/artifacts/sparkle/Sparkle/LICENSE
else
    icons=build/icon.iconset
    rm -rf $icons && mkdir $icons
    for size in 16 32 128 256 512; do
        sips -z $size $size ../../assets/pixvitta-dev-icon.png --out $icons/icon_${size}x$size.png > /dev/null
        sips -z $((size * 2)) $((size * 2)) ../../assets/pixvitta-dev-icon.png --out $icons/icon_${size}x$size@2x.png > /dev/null
    done
    iconutil -c icns $icons -o "$app/Contents/Resources/icon.icns"
fi
if [ -n "${PIXVITTA_IDENTITY:-}" ]; then
    # From the inside out, with what Apple asks for to notarize it. Sparkle
    # comes signed by its authors, and an app only loads what has its own team.
    sparkle=$app/Contents/Frameworks/Sparkle.framework
    for part in "$sparkle"/Versions/B/{XPCServices/*.xpc,Autoupdate,Updater.app} "$sparkle" "$app"; do
        codesign --force --options runtime --timestamp --sign "$PIXVITTA_IDENTITY" "$part"
    done
else
    codesign --force --sign - "$app"
fi
echo "Built $PWD/$app"
