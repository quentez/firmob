# Device plugins

Each folder is one device, compiled into Firmob. The app, the engine and `firmob-flash`
contain nothing about any device. `creative-xf1/` is the complete example and `demo/` the
smallest one.

To add a device:

1. Make `plugins/<id>/` with:
   - `image.png`: a product photo, about 720 pixels wide, on white.
   - `Cargo.toml`: copy `creative-xf1/Cargo.toml` and change the name and dependencies.
   - `src/lib.rs`: a `pub static PLUGIN` that implements `firmob_plugin::Plugin`.
2. Add it to `native/Cargo.toml` (members), `native/registry/Cargo.toml` (dependencies) and
   `native/registry/src/lib.rs` (the list).
3. Run `tools/test.sh`.

The trait is in [`native/plugin-api/src/lib.rs`](../native/plugin-api/src/lib.rs):

| Method | Runs | Does |
| --- | --- | --- |
| `info` | anywhere | What the screens say: name, improvements, versions. |
| `discover` | in the app, every 1.5 s | Lists connected units and their firmware. Never writes. |
| `prepare` | in the app | Downloads, builds and verifies the firmware. Never touches the device. |
| `install` | in `firmob-flash`, as root if `needs_root` | Writes the firmware. |
| `installed` | in the app, after the restart | Whether the device now runs it. |

Rules for `install`:

- Validate the firmware again, before opening the device: it comes from another process.
- Call `report.progress(0.0)` just before the first byte is sent. The app tells people it
  is safe to try again only when that never happened.
- After an uncertain transfer, stop. Don't retry.
