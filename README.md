# Firmob

A Mac app that installs custom firmware on supported devices, or puts the factory firmware back.

| Folder | What it is |
| --- | --- |
| `mac/` | The app: SwiftUI screens, and Sparkle for its own updates. |
| `native/` | Rust: the engine the app runs on a background thread, and `firmob-flash`, which installs firmware with administrator rights. |
| `plugins/` | One folder per device. [How to add one](plugins/README.md). |
| `tools/` | Build and test scripts. |

## Build

Needs Apple's Command Line Tools (Xcode works too) and rustup.

```sh
tools/build-app.sh                # builds mac/build/Firmob.app, Rust included, in seconds
open mac/build/Firmob.app
```

`FIRMOB_PRETEND=1 mac/build/Firmob.app/Contents/MacOS/Firmob` shows pretend devices instead, to
try the screens without hardware. `tools/build-app.sh --demo` adds a pretend device to the
real engine. `tools/test.sh` runs every test.

On macOS 14.4 or later, run `tools/screenshots.sh` to capture the app in light and dark mode
with simulated devices and updates. It saves PNGs in `mac/build/screens/` or a folder you
pass as the first argument.

Edit [Firmob.icon](mac/Firmob.icon) in Icon Composer or change the SVGs in its `Assets` folder.
With Xcode 26 or later, the build compiles the layers and generates the icon for older Macs.
After changing the artwork, run `tools/build-app.sh` with Xcode installed and copy
`mac/build/icon/Firmob.icns` to `mac/Firmob.icns` for Command Line Tools-only builds.

## Release

Raise the version in `VERSION`, then merge to `release-stable`:

```sh
git push origin main:release-stable
```

Pushes to `main` are only built and tested. A push to `release-stable` is built, tested, and published
as `v<VERSION>` (a version already released is refused). GitHub builds it, signs it, has Apple notarize it, and publishes it on
[Releases](https://github.com/quentez/firmob/releases). On each launch, the app reads `appcast.xml`
from the latest release and offers it if it's newer
([Sparkle](https://sparkle-project.org), with `mac/Sources/FirmobKit/Updates.swift` as its interface).
`tools/release.sh 0.2.0` builds one here, without notarization.

That needs these [repository secrets](https://docs.github.com/actions/security-guides/using-secrets-in-github-actions):

| Secret | What it is |
| --- | --- |
| `DEVELOPER_ID_CERTIFICATE` | A "Developer ID Application" certificate and its private key, exported from Keychain Access as a `.p12`, in base64 |
| `DEVELOPER_ID_PASSWORD` | That `.p12`'s password |
| `NOTARY_KEY` | An App Store Connect team API key (Developer role): the `.p8` file's contents |
| `NOTARY_KEY_ID`, `NOTARY_ISSUER_ID` | That key's IDs |
| `SPARKLE_PRIVATE_KEY` | The contents of `.secrets/sparkle-private-key`, which signs updates |

`.secrets/` isn't in Git. Back up the Sparkle key: without it, installed copies can't be updated.
