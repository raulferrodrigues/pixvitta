#!/bin/bash
# Builds the core and the app, and makes `build/Pixvitta Native.app`. The app
# is signed for this Mac only.
set -euo pipefail
cd "$(dirname "$0")"

# cargo reads the settings a Mac needs from .cargo/config.toml there.
flags=$PWD/build/core-system-libs.txt
mkdir -p build
[ -f "$flags" ] || touch ../core/build.rs # writes the list only when it runs
(cd ../core && PIXVITTA_CORE_SYSTEM_LIBS=$flags cargo build --release)

# The core's static library, then the system's part, as the core lists it.
link=(-Xlinker "$PWD/../core/target/release/libpixvitta_core.a" -Xlinker -lc++)
for flag in $(cat "$flags"); do link+=(-Xlinker "$flag"); done
# SwiftPM doesn't know about the core, so it wouldn't link a new one.
if [ ../core/target/release/libpixvitta_core.a -nt .build/release/Pixvitta ]; then rm -f .build/release/Pixvitta; fi
swift build -c release --product Pixvitta "${link[@]}"

app="build/Pixvitta Native.app"
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp Info.plist "$app/Contents/"
cp .build/release/Pixvitta "$app/Contents/MacOS/"
cp ../../build/icon.icns "$app/Contents/Resources/"
codesign --force --sign - "$app"
echo "Built $PWD/$app"
