# Third-party components

The XF1 plugin is part of Firmob and uses the project's GNU GPL version 3 or later.

Creative owns the product photo (`image.png`) and the device firmware. Both are
outside the scope of Firmob's GPL. Firmob downloads firmware from Creative and
patches it on the user's Mac. No Creative firmware or extracted application code
is included in the project.

- [libusb](https://github.com/libusb/libusb), LGPL-2.1-or-later, is statically linked
  through [rusb](https://github.com/a1ien/rusb) (MIT).
- Other Rust crates are listed, with exact versions, in `native/Cargo.lock`.

The [Bluetrum format tools](https://github.com/kagaimiq/bluetrum-tools) were a reference
during format research. No code from that project is included.

## Original XF1 USB Volume notice

This notice applies to the original MIT-licensed code incorporated into the plugin.

```text
MIT License

Copyright (c) 2026 XF1 USB Volume contributors

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```
