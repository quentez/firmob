# Firmob

A Mac app that installs custom firmware on supported devices, or puts the factory firmware back.

| Folder | What it is |
| --- | --- |
| `app/` | The screens, an [Exact](https://exact.expo.dev) app. |
| `native/` | Rust: the engine the app runs on a background thread, and `firmob-flash`, which installs firmware with administrator rights. |
| `plugins/` | One folder per device. [How to add one](plugins/README.md). |
| `tools/` | Build and test scripts. |

## Build

Needs Apple's Command Line Tools, Bun and rustup. The
[Exact](https://github.com/expo/exact) checkout goes in `.toolchain/exact`, at commit
`a9cc4c5752bc4980d053381d89510c3e02434556`. Git ignores `.toolchain/`.

```sh
tools/build-native.sh             # after changing native/ or plugins/
cd app && bun exact.mjs mac --run
```

`tools/build-native.sh --demo` adds a pretend device, to try the app without hardware.
`tools/test.sh` runs every test.
