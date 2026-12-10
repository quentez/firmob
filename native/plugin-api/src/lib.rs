//! What a device plugin implements. The app, the engine and `firmob-flash` know
//! devices only through this trait. plugins/README.md walks through adding one.

use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// Install the custom firmware.
    Flash,
    /// Go back to the manufacturer's firmware.
    Restore,
}

impl Action {
    pub fn name(self) -> &'static str {
        match self {
            Action::Flash => "flash",
            Action::Restore => "restore",
        }
    }
    pub fn parse(name: &str) -> Option<Action> {
        [Action::Flash, Action::Restore].into_iter().find(|a| a.name() == name)
    }
}

/// What the app shows about a device.
#[derive(Clone, Debug)]
pub struct Info {
    /// The plugin's folder name, such as "creative-xf1". Its image.png is the picture shown.
    pub id: &'static str,
    pub name: &'static str,
    pub vendor: &'static str,
    pub model: &'static str,
    /// What the custom firmware is called.
    pub custom_name: &'static str,
    pub custom_version: &'static str,
    pub improvements: &'static [&'static str],
    /// Shown before flashing. "" for none.
    pub caution: &'static str,
    /// How to connect the device.
    pub connect_hint: &'static str,
    /// How long to wait for the device to come back after an install.
    pub reboot_seconds: u64,
    /// Whether `install` must run as administrator.
    pub needs_root: bool,
}

/// One physically connected device.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Unit {
    pub serial: String,
    /// The installed firmware, as people know it; None when unknown.
    pub version: Option<String>,
    /// Whether our custom firmware is installed.
    pub custom: bool,
    /// Connected, but not identified: the app refuses to flash it.
    pub error: Option<String>,
}

/// Firmware ready to install.
#[derive(Clone)]
pub struct Firmware {
    pub bytes: Vec<u8>,
    /// What `Unit::version` must read after the install.
    pub version: String,
}

/// How `install` reports, from inside `firmob-flash`. Never fails and never blocks for long.
pub trait Report {
    /// The fraction of the firmware the device has accepted. Call it with 0.0 just
    /// BEFORE sending the first byte: from then on the device counts as touched.
    fn progress(&mut self, fraction: f64);
    /// Adds one line to the install log.
    fn log(&mut self, line: &str);
}

pub trait Plugin: Send + Sync {
    fn info(&self) -> Info;

    /// The connected units. Called every second or two, on one background thread and
    /// never during an install: do not write to devices, and keep it cheap.
    fn discover(&self) -> Result<Vec<Unit>, String>;

    /// Download, build and verify the firmware for `action`. Runs unprivileged, in the
    /// app, and must not touch the device. `status` shows a short sentence.
    fn prepare(&self, action: Action, status: &dyn Fn(&str)) -> Result<Firmware, String>;

    /// Write `firmware` to the unit with this serial. Runs in `firmob-flash`, possibly as
    /// root. `firmware` crossed a process boundary: validate it again before any USB access.
    fn install(&self, action: Action, firmware: &Firmware, serial: &str, report: &mut dyn Report)
    -> Result<(), String>;

    /// Whether `unit`, seen after the restart, runs what was installed.
    fn installed(&self, action: Action, firmware: &Firmware, unit: &Unit) -> bool {
        unit.error.is_none()
            && unit.custom == (action == Action::Flash)
            && unit.version.as_deref() == Some(&firmware.version)
    }

    /// Drop anything `discover` caches. Called after an install.
    fn forget(&self) {}
}

/// Firmob's folder in the person's Application Support.
pub fn support_dir() -> PathBuf {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| "/".into());
    home.join("Library/Application Support/Firmob")
}

/// Where the plugin keeps downloaded firmware. It may not exist yet.
pub fn firmware_dir(plugin: &str) -> PathBuf {
    support_dir().join("firmware").join(plugin)
}
