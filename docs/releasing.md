# Releasing and Versioning

Pushes to `main` publish normal Pixvitta releases on the `latest` update
channel, and pushes to `dev` publish Pixvitta Nightly prereleases on the
`nightly` channel. Both release types contain the AppImage, Debian package, and
update metadata.

Stable releases also get an Apple Silicon DMG, added by the **macOS** job once
the Linux job has published the release. It is ad-hoc signed, not notarized, so
it has no update metadata and does not update itself.

## Versioning

CI owns the version. Nobody edits the version in `package.json` by hand, in a
pull request or anywhere else. Versions use the form `X.Y.Z`:

| Event | Bump | Example |
| --- | --- | --- |
| A pull request merges into `dev` (or a direct push to `dev`) | `Z` | `0.4.2` → `0.4.3` |
| `dev` merges into `main` | `Y`, and `Z` resets | `0.4.3` → `0.5.0` |
| `dev` merges into `main` with the `release:major` label | `X` | `0.5.3` → `1.0.0` |
| A pull request straight into `main` with the `release:hotfix` label | `Z` on `main` | `0.5.0` → `0.5.1` |

How it works:

- **Nightly** (`.github/workflows/nightly.yml`) runs on every push to `dev`. It
  commits the `Z` bump to `dev`, then builds that commit and publishes it as a
  Pixvitta Nightly prerelease, `X.Y.Z-nightly.<run>.<attempt>`.
- **Stable** (`.github/workflows/stable.yml`) runs on every push to `main`. It
  computes the release version from the last release on `main`, commits it as
  `Release vX.Y.Z`, builds that commit, and publishes a normal Pixvitta
  release. It then merges `main` back into `dev`, so `dev` carries the release
  forward and the next `dev` into `main` merge has no version conflict.
- After a hotfix, `dev` never moves backwards, or Nightly users would stop
  receiving updates. `dev` takes the higher of its own next patch and the
  release: `0.5.3` with hotfix `0.5.1` becomes `0.5.4`. A `dev` with nothing
  new since the release takes the hotfix version.
- A pull request straight into `main` must have `release:hotfix` (or
  `release:major`). The **Version Check** workflow fails it without one, and the
  Stable workflow refuses to release it if it is merged anyway: add the label
  to the merged pull request and re-run the workflow. Pushing a local `dev`
  into `main` merge without a pull request is a normal minor release.
- Every platform build uses the version commit CI made, so `package.json`
  always holds the real version. Code reads it with `app.getVersion()` in the
  main process, or `buildInfo.version` in the renderer.
- The version rules live in `scripts/release-version.mjs`, with tests.

## Contributing

- Every pull request into `dev` or `main` runs the **Validate** workflow
  (`pnpm validate`: tests, typechecking, and the production build). Merge only
  when it passes.
- Do not change the version in a pull request. The **Version Check** workflow
  fails pull requests that do, and CI discards the edit if one is merged
  anyway.
- Pull after every merge before pushing again. CI pushes a version commit to
  `dev` after each merge, and to `main` and `dev` after each release.
- Label the pull request before merging it. The label is read once, when the
  merge lands, and a published version cannot be taken back.
- If a hotfix conflicts with code on `dev`, the release still ships but the
  Stable workflow's **Merge the release back into dev** job fails and lists the
  files. Merge `main` into `dev` by hand, resolve those files, and leave the
  `package.json` version to CI.

## Building packages locally

| Command | Purpose |
| --- | --- |
| `pnpm dist:linux` | Build stable-channel AppImage and Debian packages |
| `pnpm dist:linux:nightly` | Build Nightly-channel AppImage and Debian packages |
| `pnpm dist:deb` | Build only the Debian package |
| `pnpm dist:deb:nightly` | Build only the Pixvitta Nightly Debian package |
| `pnpm dist:mac` | Build ad-hoc signed macOS DMG and ZIP artifacts |

Build artifacts are written to `release/`. Linux icon generation requires
ImageMagick (`magick` or `convert`), and platform packages should be built on
their target operating system.

The icons themselves are drawn by `pnpm icon:design`, which writes the SVG and
1024px PNG for each flavor (stable, nightly, dev) into `assets/`. These fill the
whole canvas, as Linux docks expect. Stable also gets `pixvitta-icon-macos.png`,
the same icon with the margin macOS icons need, which becomes the `.icns`. Run it
after changing `scripts/design-icon.mjs` and commit what it writes; packaging
only resizes those PNGs.

## The native Linux package

Not published yet. The **Native Linux Package** workflow
(`.github/workflows/native-linux-package.yml`) builds the `.deb` of the native
app and keeps it with the run. `native/README.md` says how to build it by hand.
The package has the name of the Electron app's, so publishing it is what
replaces that app.

Its updates come from an APT repository made of files on GitHub releases, which
the package adds to the system when it is installed:

- Every stable release is a whole repository: the `.deb`, `Packages` and
  `InRelease`. The package follows `releases/latest/download/`, and the list
  there names the `.deb` by its own release, whose tag has to be `v` and the
  version.
- Nightlies share one prerelease, `nightly-apt`. Each new one adds its `.deb`
  first, and then replaces `Packages` and `InRelease`. Keep the `.deb`s of the
  last days: a system asks for the one it knew when it last read the list.

The repository is signed. Until the key exists, packages add no repository. To
make it, once:

```sh
export GNUPGHOME=$(mktemp -d)
gpg --batch --passphrase '' --quick-gen-key 'Pixvitta packages' rsa4096 sign never
gpg --armor --export > native/linux/package/repository-key.asc   # commit this
gpg --armor --export-secret-keys | gh secret set APT_SIGNING_KEY # and keep a copy somewhere safe
```

Installed packages only trust this key. If it is lost, everyone has to install
a new `.deb` by hand to get updates again.

To publish the native app, call the workflow from **Linux Release** and
**Linux Nightly Release** in place of the Electron build, and upload its files.
Those two, and the workflows that call them, have to pass `APT_SIGNING_KEY` on.

Installed Electron apps look for `latest-linux.yml` or `nightly-linux.yml` in a
release and only find the native app through it. Those releases need one that
lists the new `.deb` and says `nativeApp: true` at its top level. That line is
how the Electron app knows what it found: it explains the move before it
downloads anything, `apt` installs the package with the libraries it needs, and
the native app starts afterwards. Versions from before the Electron app knew
that line ignore it. There is no native AppImage, and the Electron one can't
update to the native app.

## The native macOS package

Not published yet either. The **Native macOS Package** workflow
(`.github/workflows/native-macos-package.yml`) builds a DMG for Apple Silicon and
keeps it with the run; `native/macos/package.sh` builds it by hand. The app in it
has the Electron app's name and bundle ID, and takes its place in Applications.
GitHub offers to start a workflow by hand only once it is on `main`.

It needs macOS 27, while the Electron app runs on macOS 13 and later, so decide
first what people with an older macOS should get: one who replaces the Electron
app with it is left with an app that doesn't open. Its DMG also has the same name
as the Electron one, so a release can only have one of the two.

With these secrets it is signed and notarized. Without them it is ad-hoc signed,
as the Electron app's is, and macOS warns about it when it is first opened.

| Secret | What it is |
| --- | --- |
| `CSC_LINK` | A "Developer ID Application" certificate with its private key, as a `.p12` file in base64 |
| `CSC_KEY_PASSWORD` | The password given to that file |
| `APPLE_ID` | The email of the Apple account |
| `APPLE_APP_SPECIFIC_PASSWORD` | An app-specific password, made at account.apple.com |
| `APPLE_TEAM_ID` | The 10 characters in brackets after the certificate's name |

Apple says most apps take less than 15 minutes, but people report that the first
one of an account can take days. The workflow waits 30 minutes, then fails and
keeps the DMG with the run. `xcrun notarytool history` says when Apple is done
with it; then `xcrun stapler staple <the DMG>` finishes it, without building again.

An "Apple Development" certificate won't do: it is only for the developer's own
Macs. The account's holder makes the other kind, all on the same Mac, as the
private key stays there:

1. In Keychain Access, choose Certificate Assistant > Request a Certificate From a
   Certificate Authority in the app's menu, and save the request to disk.
2. At [developer.apple.com](https://developer.apple.com/account/resources/certificates/add),
   choose "Developer ID Application", upload the request, and download and open
   the certificate.
3. In Keychain Access, under My Certificates, export it to the desktop as
   `certificate.p12`, with a password.

Then, in this repository:

```sh
base64 -i ~/Desktop/certificate.p12 | gh secret set CSC_LINK
for name in CSC_KEY_PASSWORD APPLE_ID APPLE_APP_SPECIFIC_PASSWORD APPLE_TEAM_ID; do gh secret set $name; done
rm ~/Desktop/certificate.p12           # once a copy is somewhere safe
```

Its updates come through [Sparkle](https://sparkle-project.org), from two files
on every stable release: the DMG and `appcast.xml`, which says what the newest
version is. `native/macos/appcast.sh` writes that one. Installed apps read the
one of the latest release, so add both files before a release becomes the latest;
until they are there, looking for updates fails.

A workflow that calls the package one has to pass on `SPARKLE_PRIVATE_KEY` and
the five secrets above, for instance with `secrets: inherit`. Without the five
the run still passes, with a warning on its page.

Updates are signed, and until the key exists packages don't look for any. To make
it, once, on a Mac, after a build of the app:

```sh
cd native/macos/.build/artifacts/sparkle/Sparkle/bin
./generate_keys                        # keeps the key in the keychain
./generate_keys -p > ../../../../../update-key.txt   # native/macos/update-key.txt: commit this
./generate_keys -x private-key         # writes the private key to a file
gh secret set SPARKLE_PRIVATE_KEY < private-key
rm private-key                         # once a copy is somewhere safe
```

Installed apps only trust this key. If it is lost, everyone has to download the
app again to get updates.
