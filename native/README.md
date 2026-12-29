# Pixvitta native

The native rewrite described in [`docs/native-app-plan.md`](../docs/native-app-plan.md).
The Linux and macOS apps view local folders, 4chan threads, and E-Hentai,
ExHentai and nhentai galleries, with what the Electron app's interface has for them: the
start screen with recent sources, the classic and immersive layouts, the
filmstrip, continuous scroll, file orders, video controls and settings. Several
of these can be open together as a mix. Items from the web can be saved to the
Downloads folder, one at a time or a whole source. What is known to be missing or wrong is listed in [`future-work.md`](future-work.md).

- `core/`: the Rust core, built as a static library with a plain C API
  ([`core/include/pixvitta.h`](core/include/pixvitta.h)). It lists folders
  and puts their files in order, decodes images to sRGB RGBA, makes and
  caches thumbnails, owns the libmpv player, and keeps the library: the
  recent sources and mixes, the settings, and the view each folder remembers. It also
  does the view calculations both UIs share: how an image fits the view, how
  it zooms and pans, and where each file sits in continuous scroll. A
  folder lists a file with an image or video extension as that kind without
  opening it, and reads the first bytes of every other file to tell whether
  it is an image or a video; TIFF and ICO are only listed by extension. A
  file listed by extension gets a header check when first shown, so an MP4
  named `.gif` plays as a video. A HEIF sequence
  can be opened as either; the extension decides which. The image
  decoder uses the content to identify the format. It decodes JPEG,
  PNG, GIF, WebP, BMP, TIFF, ICO, HEIC and AVIF (the primary image, grids
  included, through libheif, built from the release tarballs in
  [`core/vendor/`](core/vendor); HEVC decodes with libde265, AV1 with rav1d
  and its assembly), JPEG XL (through jxl-oxide; the first frame
  of an animation) and SVG and SVGZ (through resvg, at the size the file
  declares; only `data:` images, nothing outside the file). Animated GIF,
  WebP, PNG and AVIF files and HEIF sequences play. Not yet: playing
  animated JPEG XL. Some HEIC and AVIF images are refused or show wrong colours:
  see [the limits that come from libheif](future-work.md#limits-that-come-from-libheif).
  A sequence that says to turn or crop its frames plays as it is stored.
  Web sources (4chan, E-Hentai, ExHentai and nhentai) are in
  [`core/src/web/`](core/src/web/mod.rs), with the request limits, cache and
  prefetching of the Electron app. Its tests answer from memory, and never
  send a request to a real site.
- `linux/`: the Linux app, Qt 6 and QML with a thin C++ layer over the C API.
  Video is drawn by libmpv into a `QQuickFramebufferObject`. The C++ in
  `src/` exposes the core to QML; everything on screen is in `qml/`, built on
  the unstyled `QtQuick.Templates` controls, with colours in `Theme.qml`.
- `macos/`: the macOS app, in Swift over the same C API. AppKit has the
  window, the media, the scrolling and the filmstrip; SwiftUI has the start
  screen, the settings and what floats over the media, in Liquid Glass.
  Video is drawn by libmpv into a `CAOpenGLLayer`.

## Linux

Needs Rust (through rustup), CMake, make, meson (1.3 or newer), ninja,
python3, a C and C++17 compiler, nasm (on x86-64), the system's Qt 6, and
the development packages of the few system libraries video still links
(libva, libdrm, EGL, PulseAudio, ALSA, fontconfig). The core needs all but
Qt even built on its own (the corpus check, for one): its build script
builds libheif and libde265, and libmpv, FFmpeg and the libraries under
them, from [`core/vendor/`](core/vendor), and the result links the C++
standard library. [`video-plan.md`](video-plan.md) says what is bundled and
why. On Ubuntu 24.04 or Linux Mint 22:

```sh
sudo apt install cmake g++ make nasm pkg-config meson ninja-build python3 hwdata \
    libva-dev libdrm-dev libegl-dev libpulse-dev libasound2-dev libfontconfig-dev libxcb1-dev \
    qt6-base-dev qt6-declarative-dev \
    qml6-module-qtquick qml6-module-qtqml qml6-module-qtqml-models qml6-module-qtqml-workerscript \
    qml6-module-qtquick-window qml6-module-qtquick-templates qml6-module-qtquick-dialogs
```

Build from the repository root. CMake runs cargo for the core. A clean
build takes about 3 minutes on 16 cores, most of it the video libraries;
later builds only rebuild what changed.

```sh
cmake -S native/linux -B native/linux/build -DCMAKE_BUILD_TYPE=Release
cmake --build native/linux/build -j
```

No other flags are needed, even with Homebrew ahead of the system on `PATH`:

- CMake uses the system's `pkg-config` (`/usr/bin`), the only one that sees
  the system's libraries, even when another `pkg-config` comes first on
  `PATH`.
- It looks for `cargo` on `PATH`, then in `~/.cargo/bin`, then asks
  `rustup which cargo`, which covers a rustup installed by Homebrew.
- It ignores Homebrew's prefix when looking for libraries, so the app links
  the system's copies even where Homebrew has the same package.

To use a different tool, pass `-DCARGO=/path/to/cargo` or
`-DPKG_CONFIG_EXECUTABLE=/path/to/pkg-config` (or set `PKG_CONFIG`) to the
first command. These are cached, so remove the build directory to undo them.
To use a library from Homebrew, pass `-DCMAKE_PREFIX_PATH=<homebrew>/opt/<formula>`.

`MESON` and `PKG_CONFIG` (environment variables) choose other meson and
pkg-config programs for the core's own build.

Run it on a folder, a file or an address, or on nothing for the start screen:

```sh
native/linux/build/pixvitta [path...]
```

Of several, it opens the first that opens. One Pixvitta runs at a time: when
you start another, the one that runs opens what you gave it and comes to the
front.

Press `?` in the app for the keyboard shortcuts.

A build is "Pixvitta Dev" unless you pass `-DPIXVITTA_FLAVOR=stable` or
`nightly` to the first command. Each flavor has its own name, icon, settings
and cache, so they run side by side. The version is the one in `package.json`,
or what `-DPIXVITTA_VERSION=` says.

The library is `~/.config/pixvitta-native-dev/library.json`, and thumbnails
are cached in `~/.cache/pixvitta-native-dev/thumbnails` (without `-dev` in a
stable build). Files from the web are in `~/.cache/pixvitta-native/web` for
every flavor, which is emptied each time the app starts using it. Only one app
at a time can: two would send a site more requests than it allows. The one that
does holds a lock on `~/.config/pixvitta-native-web.lock`, which is not in the
cache because that can be cleared at any time. The account for ExHentai is in
`exhentai.json` next to the library, which only the user can read. None of
them is shared with the Electron app. The first time it starts, without a
library, the app takes over the Electron app's settings, recent sources, mixes
and what its folders remember, from `~/.config/Pixvitta Dev` for this flavor. It
only reads them. The account for ExHentai stays behind.

### The .deb

The package brings its own Qt, so build it with Qt's own release (6.10.1
or newer; tried with 6.12), not the system's.
[aqtinstall](https://github.com/miurahr/aqtinstall) downloads one:

```sh
aqt install-qt linux desktop 6.12.1 linux_gcc_64 -O qt --archives qtbase qtdeclarative qtsvg qtwayland icu
cmake -S native/linux -B build-deb -DCMAKE_BUILD_TYPE=Release \
    -DCMAKE_PREFIX_PATH=$PWD/qt/6.12.1/gcc_64 -DPIXVITTA_FLAVOR=stable
cmake --build build-deb -j
(cd build-deb && cpack)
```

The other libraries it needs come from the system it is installed on, which
has to be at least as new as the one it was built on. It needs `dpkg-dev` and
`file` to find out which those are. Debian 12, with meson from pip, is the
oldest it builds on; a package made there also installs on Ubuntu 24.04 and
newer.

A nightly's program is called `pixvitta-nightly`, in the build directory too.

The package has the name of the Electron app's, `pixvitta` or
`pixvitta-nightly`, so installing it replaces that app. It leaves that app's
settings alone.

The system updates the package like any other. Settings also checks for a new
version and installs it, by asking the system to through PackageKit, and the
app then starts again as the new version. By itself the app only looks at what
the system already knows, so it sends no requests of its own for this.

## macOS

Needs macOS 27 or newer on Apple Silicon, Xcode or its command line tools
(`xcode-select --install`), Rust (through rustup), CMake, meson (1.3 or
newer), ninja, python3 and pkg-config. With Homebrew:

```sh
brew install cmake meson ninja pkgconf
```

Build and run:

```sh
native/macos/build.sh
open "native/macos/build/Pixvitta Dev.app"
```

This makes a development build, which has its own name, icon, library and cache
and can be used next to a stable one (`PIXVITTA_FLAVOR=stable`), though not on
the web at the same time. There is no Nightly for macOS. The version is the one in `package.json`, or
`PIXVITTA_VERSION`.

`native/macos/package.sh` puts the stable app in a DMG.

The first build takes about 10 minutes on an M2, half of it Swift preparing
the system's own modules. The app is ad-hoc signed, so another Mac warns about
it. `docs/releasing.md` says how to sign and notarize it.
It opens folders, images and videos from the Finder too (Open With), and
`Contents/MacOS/Pixvitta <path>` opens one from a terminal.

The library and the account for ExHentai are in
`~/Library/Application Support/Pixvitta Native Dev`, and the thumbnails in
`~/Library/Caches/Pixvitta Native Dev`; without the `Dev` for a stable build.
Files from the web are in `~/Library/Caches/Pixvitta Native/web` for both, and
the lock is `~/Library/Application Support/Pixvitta Native Web.lock`.
The first start takes over the Electron app's library as on Linux, from
`~/Library/Application Support/Pixvitta Dev`, or `Pixvitta` for a stable build.

To time opening a folder and holding Next, in the real app on a hidden display
(it needs `Xvfb` and `xdotool`), build the app with `-DPIXVITTA_BENCH=ON`, which
no build that ships has, then:

```sh
native/bench/scrub.py native/linux/build/pixvitta <folder>
```

The core's tests need the settings in `core/.cargo/config.toml`, which cargo
only reads there:

```sh
cd native/core && cargo test --release
```

To time making thumbnails, with nothing cached and then from the cache, by
format:

```sh
cargo run --release --manifest-path native/core/Cargo.toml --example thumbnails -- <folder>
```

## The web

Never try the apps against the real sites: they limit requests. This answers
for them, with a thread and three galleries, and prints what to open and the
variable that sends the app there:

```sh
node native/fake-web.mts
```

With the variable set, the app stays apart from the ones on the real web: the
folder for files from the web and the lock have `.test` added to their names, and
on Linux it runs beside a Pixvitta that is already open. The library and the
account are still the build's own.

The gallery on ExHentai needs an account: 42 as `ipb_member_id`, and anything as
`ipb_pass_hash`.

## Corpus

[`corpus/`](corpus) holds the sample files the core must open, and
[`corpus/corpus.toml`](corpus/corpus.toml) says what each must produce. Run
the check, with the core's unit tests, from the repository root:

```sh
cargo test --release --manifest-path native/core/Cargo.toml
```

For each sample it checks that the file opens, that its size is right, and
for images that the pixels roughly match a reference. Images are also
played through the animation API: each frame's duration (and pixels, where
there is a reference per frame), and that the first frame follows the last. Videos go through
the core's libmpv: their first video frame must decode, and their audio if
they have an audio track, and their size and duration must match. Formats the core can't decode yet
are listed with `expected_failure`. The run fails if a sample that should
pass doesn't, or if an expected failure starts passing (then remove the
line). It also lists `corpus/samples/scan/`, a folder of mislabelled files,
and checks which are listed and as what. To add a sample, put the file in
`corpus/samples/<format>/` and add a `[[sample]]` entry;
[`corpus/README.md`](corpus/README.md) has the details and how the existing
files were made.
