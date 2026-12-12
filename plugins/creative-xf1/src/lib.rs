//! Creative XF1 (MF1730): USB volume control and knob sync.

mod catalog;
mod download;
mod feedback;
mod format;
mod fot;
mod usb;

use catalog::{RELEASE, RELEASES, Release};
use firmob_plugin::{Action, Firmware, Info, Plugin, Report, Unit};
use format::ensure;
use fot::Kind;
use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

const ID: &str = "creative-xf1";

pub struct CreativeXf1 {
    /// What each current connection turned out to be.
    seen: Mutex<Option<HashMap<usb::Connection, Unit>>>,
}

pub static PLUGIN: CreativeXf1 = CreativeXf1 { seen: Mutex::new(None) };

/// Refuses anything but the reviewed image for this action and version.
fn check(action: Action, firmware: &Firmware) -> Result<&'static Release, String> {
    let (release, kind) = fot::identify(&firmware.bytes)?;
    let wanted = match action {
        Action::Flash => Kind::Patched,
        Action::Restore => Kind::Official,
    };
    ensure(
        kind == wanted && release.version == firmware.version,
        format!("This needs {} firmware {}; got {} {}", wanted.name(), firmware.version, kind.name(), release.version),
    )?;
    Ok(release)
}

fn inspect(found: &usb::Found) -> Result<Unit, String> {
    let revision = found.connection.2;
    let version = RELEASES.into_iter().find(|r| r.usb_revision == revision).map(|r| r.version.to_string());
    Ok(Unit { serial: usb::read_serial(&found.device)?, version, custom: usb::is_patched(&found.device)?, error: None })
}

impl Plugin for CreativeXf1 {
    fn info(&self) -> Info {
        Info {
            id: ID,
            name: "Creative XF1",
            vendor: "Creative",
            model: "MF1730",
            custom_name: "USB volume",
            custom_version: RELEASE.version,
            improvements: &[
                "Mac volume keys and slider control the speakers over USB",
                "Turning the speaker’s knob updates the volume on your Mac",
                "Volume changes without interrupting playback",
            ],
            caution: "",
            connect_hint: "Connect the speakers to power and to this Mac with a USB data cable, then turn them on.",
            reboot_seconds: 60,
            // macOS only lets root detach its USB driver.
            needs_root: true,
        }
    }

    fn discover(&self) -> Result<Vec<Unit>, String> {
        let mut seen = self.seen.lock().unwrap_or_else(PoisonError::into_inner);
        let known = seen.take().unwrap_or_default();
        let mut present = HashMap::new();
        for found in usb::find()? {
            let unit = match known.get(&found.connection) {
                Some(unit) if unit.error.is_none() => unit.clone(),
                _ => inspect(&found).unwrap_or_else(|error| Unit { error: Some(error), ..Unit::default() }),
            };
            present.insert(found.connection, unit);
        }
        let units = present.values().cloned().collect();
        *seen = Some(present);
        Ok(units)
    }

    fn prepare(&self, action: Action, status: &dyn Fn(&str)) -> Result<Firmware, String> {
        let directory = firmob_plugin::firmware_dir(ID);
        let (release, bytes) = match action {
            Action::Flash => {
                status("Downloading official firmware…");
                let official = download::official(&directory, &RELEASE)?;
                status("Applying the patch…");
                (&RELEASE, fot::patch_volume(&official)?)
            }
            Action::Restore => {
                status("Checking for the latest official firmware…");
                let release = download::latest_official_release()?;
                status("Downloading official firmware…");
                (release, download::official(&directory, release)?)
            }
        };
        let firmware = Firmware { bytes, version: release.version.to_string() };
        check(action, &firmware)?;
        Ok(firmware)
    }

    fn install(&self, action: Action, firmware: &Firmware, serial: &str, report: &mut dyn Report) -> Result<(), String> {
        check(action, firmware)?;
        let start = serde_json::json!({
            "event": "start", "serial": serial, "action": action.name(), "firmware_version": firmware.version,
            "bytes": firmware.bytes.len(), "sha256": fot::sha256(&firmware.bytes),
        });
        report.log(&start.to_string());
        usb::capture_messages();
        let result = usb::open_speaker(serial)
            .and_then(|mut speaker| usb::transfer(&mut speaker, &firmware.bytes, report, usb::SETTLE));
        if let Err(error) = &result {
            // libusb names the macOS error its own error code hides ("Other error").
            for message in usb::messages() {
                report.log(&serde_json::json!({"event": "libusb", "message": message}).to_string());
            }
            report.log(&serde_json::json!({"event": "error", "error": error}).to_string());
        }
        result
    }

    fn forget(&self) {
        *self.seen.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }
}

#[cfg(test)]
mod tests;
