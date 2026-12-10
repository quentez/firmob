# Third-party components

This folder contains no Creative firmware or extracted application code. Firmware is
downloaded from Creative by the person using the app and patched on their Mac; the MIT
license here does not cover it.

`image.png` is Creative's product photo. It belongs to Creative and the MIT license does not cover it.

- [libusb](https://github.com/libusb/libusb), LGPL-2.1-or-later, is statically linked
  through [rusb](https://github.com/a1ien/rusb) (MIT).
- Other Rust crates are listed, with exact versions, in `native/Cargo.lock`.

The [Bluetrum format tools](https://github.com/kagaimiq/bluetrum-tools) were a reference
during format research. No code from that project is included.
