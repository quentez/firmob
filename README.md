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

## License

Copyright © 2026 Firmob contributors.

You can use, modify and redistribute Firmob under the [GNU General Public License](LICENSE),
version 3 or any later version (`GPL-3.0-or-later`). Firmob comes without warranty.
This covers the Mac app, Rust engine and helper, plugins, build tools, tests, documentation
and original artwork.

Creative retains the rights to its product photo and firmware. See the
[XF1 notices](plugins/creative-xf1/THIRD_PARTY.md) for details and the original XF1
copyright notice. Sparkle and the Rust dependencies retain their own licenses.

Choose **Firmob → Show Licenses** in the app to read the bundled notices. Each
[release](https://github.com/quentez/firmob/releases) includes links to its source code.
