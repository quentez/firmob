//! A pretend device for tests and for trying the app (`tools/build-native.sh --demo`).
//! Words in ~/Library/Application Support/Firmob/demo.txt drive it:
//! "absent", "custom" (installed), "fail-before", "fail-during".
use firmob_plugin::*;
use std::{fs, path::PathBuf, thread::sleep, time::Duration};

pub struct Demo;
pub fn plugin() -> &'static dyn Plugin {
    &Demo
}

fn file() -> PathBuf {
    support_dir().join("demo.txt")
}
fn says(word: &str) -> bool {
    fs::read_to_string(file()).unwrap_or_default().split_whitespace().any(|w| w == word)
}

impl Plugin for Demo {
    fn info(&self) -> Info {
        Info {
            id: "demo",
            name: "Demo Speaker",
            vendor: "Example",
            model: "D-1",
            custom_name: "Better firmware",
            custom_version: "2.0",
            improvements: &["Goes to eleven", "Remembers your settings"],
            caution: "This is a pretend device.",
            connect_hint: "Plug in your imagination.",
            reboot_seconds: 4,
            needs_root: false,
        }
    }
    fn discover(&self) -> Result<Vec<Unit>, String> {
        if says("absent") {
            return Ok(vec![]);
        }
        Ok(vec![Unit { serial: "DEMO-1".into(), version: Some("2.0".into()), custom: says("custom"), error: None }])
    }
    fn prepare(&self, _: Action, status: &dyn Fn(&str)) -> Result<Firmware, String> {
        status("Downloading firmware…");
        sleep(Duration::from_millis(800));
        Ok(Firmware { bytes: b"demo".to_vec(), version: "2.0".into() })
    }
    fn install(&self, action: Action, firmware: &Firmware, _: &str, report: &mut dyn Report) -> Result<(), String> {
        if firmware.bytes != b"demo" || says("fail-before") {
            return Err("The device refused the update.".into());
        }
        for step in 0..=100 {
            report.progress(step as f64 / 100.0);
            report.log(&format!("step {step}"));
            sleep(Duration::from_millis(30));
            if step == 40 && says("fail-during") {
                return Err("Transfer stopped at 0x400.".into());
            }
        }
        let word = if action == Action::Flash { "custom" } else { "" };
        fs::write(file(), word).map_err(|e| e.to_string())
    }
}
