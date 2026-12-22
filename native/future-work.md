# Future work

What is known to be missing or wrong in the native app as built so far. Each
entry records the problem and the proposed direction, so it can be picked up
without repeating the investigation. Steps of
[the plan](../docs/native-app-plan.md#order) that have not been started
(packaging, updates) are not repeated here.

Remove an entry when it is done.

Image work is deferred: video and the app come first, and nothing under
[Deferred: images](#deferred-images) is planned soon.

## Folder scan

### Some audio files are listed as videos

`.ogg` is trusted as video by extension, as in the Electron app, so an
audio-only `.ogg` is listed and has no picture. An MP4 audio file with a
generic brand (`isom`, `mp42`) and no extension is listed as video too,
because the brands can't tell them apart.

## Both interfaces

### Parts of the Electron app's interface that are missing

- Interface zoom (Shift+Ctrl+= and Shift+Ctrl+- on Linux).
- The glow around the media.
- Translations. On Linux the text is wrapped in `qsTr`, but there are no
  translation files.

## Linux interface

### Smaller than in the Electron app

- Blur behind menus and dialogs. Qt's blur needs a newer version than 6.4,
  so they are more opaque instead.
- Ctrl and the wheel to change the column width in continuous scroll.
  Ctrl+= and Ctrl+- do it.

### Touchscreens can't scroll or zoom

The gestures are for a mouse or a touchpad.

## macOS interface

### Items from the web can't be saved

The core does it, and the Linux app has the buttons, the panel and the menu
entries for it (`Downloads` in `linux/src/downloads.h`).

## Video

### VA-API copies every frame on X11

Qt draws with GLX on X11, and only an EGL context takes VA-API frames from
the GPU directly, so on Intel and AMD under X11 mpv uses `vaapi-copy`: it
decodes on the GPU and copies each frame back through the CPU. Fine at
1080p; costly at 4K or high frame rates. NVDEC keeps frames on the GPU,
and VA-API under Wayland should too (untested).

Forcing EGL (`QT_XCB_GL_INTEGRATION=xcb_egl`) was tried: with Qt 6.4
(Ubuntu 24.04, Mint 22) and NVIDIA 580 the whole window is black, images
included ([QTBUG-106065](https://bugreports.qt.io/browse/QTBUG-106065),
closed out of scope for 5.15 to 6.4).

Proposed direction: try EGL on X11 again when the oldest supported Qt is
newer, on NVIDIA and on Intel or AMD. The core already passes the render
node whenever the context is EGL, so it would only take setting
`QT_XCB_GL_INTEGRATION=xcb_egl` in `linux/src/main.cpp`.

### A panic on one of rav1d's worker threads still ends the app

A panic in a decoder on the calling thread becomes an error. rav1d decodes
on its own threads, where a panic cannot be caught and would leave the call
waiting forever, so a hook aborts the process instead
(`abort_on_worker_panic` in `core/src/av1.rs`). No file in the test sets or
the corruption runs triggers it. AV1 video goes through rav1d too (FFmpeg
calls it), so this covers playback as well as AV1 images.

Proposed direction: look again when rav1d is upgraded; decoding in a
separate process would contain it but is a large change.

### Encrypted cookies can't be read on KDE

On KDE, Chrome and its relatives keep the password of their cookies in
KWallet through KWallet's own API, in the folder "Chrome Keys". The app asks
the Secret Service, where KDE shows them without the attributes to find them
by. So the sign-in dialog says that the cookies are locked, and the user
pastes them. Firefox works.

Proposed direction: ask KWallet over D-Bus (`org.kde.KWallet`), tried on a
real KDE desktop.

## Not yet seen working

- Signing in to ExHentai with the account of a real browser. The files and the
  keyring's passwords were made up for the test, after what Firefox and
  Chromium are known to write.
- The Linux interface on Qt 6.4, the oldest version it accepts, and under
  Wayland. It has only run on Qt 6.10 under X11.
- VA-API decoding of any kind, zero-copy (Wayland) or `vaapi-copy` (X11).
  Only NVDEC has been seen working, on an NVIDIA card. Under EGL the render
  node reaches libva, which found no VA-API driver on that machine.
- The macOS app with a real pointer and trackpad, in full screen, with
  sound, and opened from the Finder. It has only been driven by events sent
  to a window off the screen.

## Deferred: images

Not planned soon. Recorded so the investigation isn't repeated when image
work resumes.

### Animated AVIF and HEIF sequences don't play

An animated AVIF or a HEIF image sequence shows its still image, if it has
one. Before AVIF went through libheif it was refused outright.

Proposed direction: read the frames through libheif's sequence (track) API
and hand them to the core's animation API (`pv_animation_*`), as GIF and
WebP are. The rav1d plugin in `core/src/heif_shim.cc` returns one picture
per decoder today and would have to return every frame.

### Animated JPEG XL shows only its first frame

Proposed direction: jxl-oxide gives each frame with its duration and does
the blending; feed them to the animation API.

### Animated PNG shows only its first frame

The Electron app plays APNG, so this is a regression. `Animation::open` in
`core/src/image.rs` only plays GIF and WebP.

Proposed direction: the image crate's PNG decoder gives APNG frames through
`apng()`; play them through the same path as GIF and WebP.

### Variants of supported formats that no sample covers

The corpus has one or two files each for JPEG, PNG, BMP and TIFF, so these
are untested and may fail:

- JPEG: arithmetic-coded, lossless and 12-bit files (zune-jpeg may refuse
  them).
- TIFF: only the first page of a multi-page file is shown; old-style JPEG,
  CCITT fax, floating-point and unusual sample layouts.
- BMP: RLE, 16-bit bitfields, and BMPs that embed a JPEG or PNG.

Proposed direction: add samples for each to the corpus first, to find out
which are real gaps.

### CUR cursor files are not opened

They are neither listed by extension nor recognised by content, though the
ICO decoder could read most of them.

### HDR and wide-gamut files without an ICC profile have wrong colours

For HEIC and AVIF, libheif applies the matrix and range from the file's
colour information (nclx) and nothing else. Primaries and transfer function
are not converted, so a BT.2020 PQ or HLG picture without an ICC profile
opens with washed-out or dark colours. Files with an ICC profile are
converted to sRGB correctly.

Proposed direction: read the nclx from the image handle, build a moxcms
profile from its code points and convert to sRGB, as the ICC path does. PQ
and HLG also need tone mapping down to SDR; that needs a curve chosen and a
reference to compare against. Output stays sRGB and SDR, as the plan says.

### Limits that come from libheif

- An image whose coded size is larger than the size the file declares for
  it is refused. libheif checks this on purpose. Two test files hit it: a
  damaged one, and a layered AV1 image that shows a smaller layer. libavif
  opens both.
- An image cropped (`clap`) at an odd offset in 4:2:0 or 4:2:2 comes out at
  the right size with wrong colours, up to about 24 levels off. libheif
  loses the colour information while cropping.
- A tiled image with alpha over about 64 megapixels is refused, as is any
  tiled image within about 3% of the 134-megapixel limit. libheif's budget
  against decoding the same tiles repeatedly allows twice the pixel limit
  across a grid and its tiles.
- `with_explicit_unspecified_colour` in `core/src/heif.rs` rewrites a colour
  box that says "unspecified, full range", because libheif reads it as no
  box at all. Windows' AVIF encoder writes such boxes.

None of these has been reported to the libheif project. Proposed direction:
report the first, second and fourth upstream, and look at each again when
libheif is upgraded; the rewrite can go once libheif honours such a box.

### Hostile SVG files can take seconds to minutes to render

Issue #81. They no longer crash the app, but nothing bounds the time.

### Where AVIF decoding time goes is not measured

A 12-megapixel AVIF takes about 264 ms with rav1d's assembly, down from 377
ms without. The rest is probably libheif's colour conversion, which runs on
one thread, but it was not measured.

### Large images are always decoded in full

The plan decodes a large image at screen size first and at full resolution
when the user zooms in. The C API has no way to ask for a smaller size yet.

### TIFF and ICO files without their extension are not listed

The scan only lists them by extension: TIFF because camera RAW files start
the same way, ICO because its four-byte header is too weak to trust. A
mislabelled or extensionless one is skipped.
