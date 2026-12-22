# Parity with the Electron app

What the native apps still need to do everything the Electron app does as of
**2026-12-22** (`dev` at `aed7f40`, version 1.8.1). This list is the finish
line of [the plan](../docs/native-app-plan.md). When every row is done, the
native apps can replace Electron.

Every state here was read from the native code, not from other documents.
Update a row in the pull request that changes it.

- **Since**: the Electron pull request that added it after the plan was
  written (`ce9e14e`, 2026-11-09), or `before` if Electron already had it then.
- **State**: ✅ done, 🟡 partly done (the row says what differs), ❌ missing,
  — nothing to do there.
- Electron paths are from `src/`, native ones from `native/`.

Not gaps:

- What the plan rules out: HDR and wide-gamut output, camera RAW, PSD.
- The same thing done the platform's way. On macOS the settings are a window,
  the filmstrip is a sidebar, the counter is in the title bar, and refresh,
  loop and fullscreen are in the menus.
- Pull requests since the plan that only touched tests, CI, docs or the native
  apps.

## Sources and collections

| Feature | Since | Core | Linux | macOS | Electron code and notes |
| --- | --- | --- | --- | --- | --- |
| Collections that aren't one folder: items with an ID, a title, and what the source can do (sort, refresh, open its page) | before | ❌ | ❌ | ❌ | `shared/media.ts`, `main/library/`. The C API is built on folders and paths (`pv_folder`, `pv_library_scan`). Everything below in this section needs this first |
| Request broker: one queue per policy, priorities, delay after every request, halt and quit on HTTP 429 with the "Request limit reached" dialog | before | ❌ | ❌ | ❌ | `main/requestBroker/`. The rules move unchanged. Each provider's limits are in its `requestPolicies.ts` or `index.ts` |
| Resource cache, 2 GB, cleared on launch | before | ❌ | — | — | `main/resourceCache/` |
| Prefetch (5 next, 5 previous, then up to 20 next) and cancelling what nobody needs | before | ❌ | — | — | `main/providerRuntime/README.md` is the spec |
| 4chan threads | before | ❌ | ❌ | ❌ | `main/library/providers/fourChan/`, `docs/fourchan-thread-mvp.md` |
| nhentai galleries | before | ❌ | ❌ | ❌ | `providers/nhentai/`, `docs/nhentai-provider.md` |
| E-Hentai galleries, with sprite thumbnails and image-limit detection | before | ❌ | ❌ | ❌ | `providers/eHentai/`, `docs/e-hentai-provider.md` |
| ExHentai galleries, with sign-in | before | ❌ | ❌ | ❌ | `providers/exHentai/`. The plan decides how: `WKWebView` on macOS, cookie import on Linux |
| Open from the web: form on the start screen, button and dialog in the viewer, button in the empty state | before | — | ❌ | ❌ | `renderer/folder-picker/`, `parts/controls/WebSourceDialog.tsx` |
| Why a web source didn't open, one message per cause, with "Sign in" where that helps | before | ❌ | ❌ | ❌ | `folder-picker/SourceOpenError.tsx`. The native error notice only knows folder errors |
| Source title, and a link that opens its page in the browser | before | ❌ | ❌ | ❌ | `parts/controls/SourceInfo.tsx`. Folder names show already |
| Accounts in Settings: status, sign in, sign out, show the sign-in window; signing in after an error reopens the source | #73 | ❌ | ❌ | ❌ | `shared/accounts.ts`, `parts/settings/AccountRow.tsx`. Showing the status never sends a request |
| Recents with a title and a kind, web sources included | before | 🟡 | 🟡 | 🟡 | `main/stores/recentSources.ts`. Native recents are folder paths. The list, its limit of 10 and removing work |

## Mixes

| Feature | Since | Core | Linux | macOS | Electron code and notes |
| --- | --- | --- | --- | --- | --- |
| Several sources as one collection, in zipper order; IDs stay stable as sources come and go; a source that fails keeps its items and shows its error | #71 | ❌ | ❌ | ❌ | `main/library/mergedSources.ts`, `librarySession.ts`, `docs/mixes-feature-plan.md` |
| Sources of a mix that are off screen stand by, and a new one prefetches from where it will first show | #71 | ❌ | — | — | "Several collections on one screen" in `main/providerRuntime/README.md` |
| Sources panel (Ctrl/Cmd+B): add by URL, path, folder or recent; remove; errors; toolbar button with the count, red after a failure | #71 | — | ❌ | ❌ | `parts/sources/`, `parts/controls/ViewButtons.tsx` |
| Add Folder (Ctrl/Cmd+Shift+O) | #71 | — | ❌ | ❌ | `main/menus/appMenu.ts` |
| "Replace the mix?" before another open; "already in the mix" notice; the source's title in the file name flash and filmstrip tooltip | #71 | — | ❌ | ❌ | `parts/sources/ReplaceConfirmation.tsx`, `SourceNotice.tsx` |
| Saved mixes in recents: pin, rename, remove, reopen | #72 | ❌ | ❌ | ❌ | `docs/recent-sources.md` is the spec |
| Plain keys stay in text fields (arrows, J, K, L), Ctrl/Cmd shortcuts still work; a field has an edit menu | #70, menu before | — | ❌ | ❌ | `shared/viewerKeys.ts`. Native has no text fields yet, so check this with the first one. macOS also needs Undo, Cut, Paste and Select All in its Edit menu, where Cmd+C is Copy Image now |

## Downloads

| Feature | Since | Core | Linux | macOS | Electron code and notes |
| --- | --- | --- | --- | --- | --- |
| Download the current file (button, Numpad 0, context menu) or the whole collection, one at a time at low priority | before | ❌ | ❌ | ❌ | `main/media/downloadManager.ts`, `mediaDownload.ts` |
| Download panel, and progress badges on the media and the filmstrip | before | — | ❌ | ❌ | `parts/downloads/` |
| Context menu of a web file: Download File, Copy Image or File, Copy Media URL | before | ❌ | ❌ | ❌ | `main/media/mediaContextMenu.ts`. The menu for local files is done |

## Video

| Feature | Since | Core | Linux | macOS | Electron code and notes |
| --- | --- | --- | --- | --- | --- |
| Own control bar: play, mute, volume, time, seeking that pauses and resumes, fading, "Show video controls" | #108 | ✅ | ✅ | ✅ | `parts/media-viewer/VideoControls.tsx`, native `VideoControls.qml` and `Overlays.swift` |
| Letting go at the very end stops there | #108 | ✅ | ✅ | ✅ | Checked by driving the player. With the `vp9.webm` sample it stops on the last frame but never reports the end, so the bar may keep showing Pause: look at it in the app |
| Fullscreen button on the bar | #108 | — | ❌ | ❌ | |
| How much is buffered, on the seek bar | #108 | ❌ | ❌ | ❌ | `pv_playback` has no such field |
| Time under the pointer over the seek bar | #108 | — | ✅ | ❌ | |
| Volume slider slides out from the mute button | #108 | — | 🟡 | 🟡 | Always visible |
| Unmuting at volume 0 goes to full volume | #108 | — | ✅ | ❌ | On macOS it stays silent: `Overlays.swift` only flips the mute |
| Up and Down on a focused slider (5% volume, 5 s); the bar stays while it has keyboard focus | #108 | — | ❌ | ❌ | `Slider.qml` can't take focus. macOS has the system slider's own keys at most, and its bar ignores focus |
| Time text hides on a narrow video | #108 | — | ❌ | ❌ | Under 260 px in Electron |
| In continuous scroll, every video has its own bar and can be clicked | #108 | 🟡 | 🟡 | 🟡 | One player, for the current video. Others show their first frame. Needs several `pv_player`s, or a click that makes that video the current one |
| The screen stays on while a video plays | before | — | ❌ | ✅ | Chromium does it by itself. libmpv's render API doesn't, and the Linux app asks nobody |
| Media keys and the desktop's player controls | before | — | ❌ | ❌ | Also Chromium's own. Not tried in the Electron app; check there first |

## Viewer

| Feature | Since | Core | Linux | macOS | Electron code and notes |
| --- | --- | --- | --- | --- | --- |
| Reverse file order, in the order menu and Settings | #103 | ✅ | ✅ | ✅ | In a mix each folder is reversed before interleaving: part of mixes |
| Each folder remembers its order, reverse, layout, media size and view mode | #109 | ✅ | ✅ | ✅ | Web sources and mixes must use the app's settings instead: part of those |
| Filmstrip: outline on the current tile, icon where there is no thumbnail, video badge | #63 | — | ✅ | ✅ | |
| Counter with digits of equal width | #63 | — | ❌ | — | `Counter` in `ControlButtons.qml` |
| **Glow effects** setting, off by default | #63 | ❌ | ❌ | ❌ | Start screen background, Open Folder button, URL fields, current filmstrip tile. Search the CSS for `data-glow` |
| Blur behind dialogs | #63 | — | ❌ | — | Needs a newer Qt than 6.4 |
| Interface zoom (Shift+Ctrl/Cmd with =, - and 0) | before | — | ❌ | ❌ | `main/windows/windows.ts` |
| Names sort as the language does | before | 🟡 | — | — | `Intl.Collator` in `mediaScanner.ts`. `natural_cmp` in `core/src/folder.rs` compares characters, so "Élan" comes after "zebra" |
| Animated PNG and AVIF play | before | ❌ | — | — | Only the first frame shows. See [future-work.md](future-work.md#deferred-images) |
| Blurred thumbnail and spinner while a file loads | before | — | 🟡 | 🟡 | Native shows the sharp thumbnail, which suits local files. Matters once files come from the web |
| Arrows step with any modifier held; "?" also closes the shortcuts | before | — | 🟡 | 🟡 | Native takes plain arrows only, and "?" only opens |
| "Next" button when a file can't be shown | before | — | ✅ | ❌ | `StageMessage` in `Overlays.swift` |

## Start screen and settings

| Feature | Since | Core | Linux | macOS | Electron code and notes |
| --- | --- | --- | --- | --- | --- |
| New look: recent rows with an icon and a remove button on hover | #63 | — | ✅ | ✅ | `renderer/folder-picker/` |
| Settings button on the start screen | #78 | — | ✅ | ❌ | macOS has Cmd+, and the menu |
| Version under the name | #63 | — | ❌ | ❌ | The native apps have no real version yet: `Info.plist` says 0.0.0 |
| Icon and badge of the flavour (Nightly, dev) | #63 | — | ❌ | ❌ | Comes with flavours, below |
| Dot on the settings button when there is an update | before, start screen #78 | — | ❌ | ❌ | Comes with updates, below |
| Brazilian Portuguese | before | ❌ | ❌ | ❌ | `renderer/i18n/_gt/pt-BR.json`. The plan defers it, see choice 3 |

## Shipping

| Feature | Since | Linux | macOS | Electron code and notes |
| --- | --- | --- | --- | --- |
| Packages: .deb and AppImage; DMG for Apple Silicon | DMG #116, others before | ❌ | 🟡 | `docs/releasing.md`. macOS has `build.sh`, which makes an app for that Mac only |
| Stable and Nightly side by side, each with its own data and icon | before | ❌ | ❌ | `main/app/`, `scripts/build-linux.mjs` |
| Images and videos open with the app from the file manager | before | ❌ | ✅ | Linux needs a desktop file with the MIME types in `package.json`. macOS lists the app under Open With, but not as the default |
| Opening a file while the app runs uses the open window | before | ❌ | ✅ | `requestSingleInstanceLock` in `main/main.ts`. A second Linux launch opens another app, and both write the same `library.json` |
| Updates: check at start and every 4 hours, and a button in Settings to check, download and restart | before | ❌ | ❌ | `main/updates/`. The plan has an APT repository and Sparkle instead. Electron on macOS doesn't update itself |

## Order

Each step only needs the ones before it, unless it says otherwise.

1. **Small gaps in the local viewer.** Needs nothing: the video bar, keeping
   the screen on, sorting, glow, interface zoom, one running app on Linux,
   animated PNG and AVIF. Good to do alongside any other step.
2. **Collections in the core.** Items and sources in the C API in place of
   folder paths, and recents with a title and a kind. Do it before any web
   code, with mixes in mind: a collection has one or more sources.
3. **Broker, cache and prefetch**, with a fake web for tests, as
   `src/main/testing/fakeWeb.ts` is for Electron. Tests never touch a real
   site. Port the broker's and the runtime's tests with them.
4. **Providers and the web interface**: 4chan first (smallest, no account),
   then nhentai, E-Hentai, and ExHentai with accounts. A video plays from its
   cached file, so the player can go on opening paths.
5. **Downloads**, and the context menu of web files. Needs 3 and 4.
6. **Mixes**, then saved mixes. Mixes of folders need only 2, so this can go
   before 3. Standing by needs 3.
7. **Shipping**: versions, flavours, packages, updates. Needs none of 2 to 6.
   Starting early is worth it, because bundling Qt is the largest unknown.
8. **Replace Electron**, once every row is done and the choices below are made.

## For the user to choose

1. **What happens to Electron's data?** Native keeps its own
   `library.json`. *Suggested: import settings, recents, saved mixes and folder
   settings from Electron once, on first start.*
2. **Which browsers can Linux import ExHentai cookies from?** *Suggested:
   Firefox and pasting by hand first, Chrome later, because it encrypts them.*
3. **Is Portuguese part of parity?** Electron's translation is older than
   mixes, and the plan defers it. *Suggested: leave it out.*
4. **Must there be an AppImage before Electron goes?** The plan holds it back
   until the .deb is solid, but Electron's AppImage users would get no more
   updates. *Suggested: yes, as the last package.*
5. **Pay for an Apple Developer ID?** Without one, macOS warns about the app
   when it is first opened. Electron has the same problem today, so parity
   doesn't need it.
6. **Do glow and interface zoom belong on macOS?** They are unusual there.
   They are listed as gaps because the goal is full parity.
7. **What about features Electron gets after this date?** *Suggested: the pull
   request that adds one adds its row here, so the list stays true.* It also
   means the finish line moves.
