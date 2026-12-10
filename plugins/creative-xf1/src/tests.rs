//! Image tests need Creative's firmware, which is not in this repository. Set
//! XF1_TEST_FIRMWARE to a folder holding <version>/<file>.fot for both releases.

use super::*;
use crate::catalog::RELEASE_1_1;
use crate::format::{crc16, crypt, put_u16};
use std::path::PathBuf;

struct Nothing;
impl Report for Nothing {
    fn progress(&mut self, _: f64) {
        panic!("touched the device");
    }
    fn log(&mut self, _: &str) {
        panic!("got past validation");
    }
}

#[test]
fn crc_known_vectors() {
    assert_eq!(crc16(b"123456789", 0xFFFF), 0x29B1);
    assert_eq!(format::crc32(b"123456789"), 0xCBF43926);
}

#[test]
fn scrambler_round_trips() {
    let data: Vec<u8> = (0..512).map(|i| i as u8).collect();
    assert_eq!(crypt(&crypt(&data, 0x12345678), 0x12345678), data);
    assert_ne!(crypt(&data, 0x12345678), data);
}

#[test]
fn unknown_images_are_refused_before_usb() {
    for bytes in [vec![], b"FOT\0".to_vec(), vec![0; RELEASE.size]] {
        assert!(fot::identify(&bytes).is_err());
        assert!(fot::patch_volume(&bytes).is_err());
        assert!(fot::validate(&bytes, None).is_err());
        let firmware = Firmware { bytes, version: RELEASE.version.into() };
        for action in [Action::Flash, Action::Restore] {
            assert!(PLUGIN.install(action, &firmware, "SN", &mut Nothing).is_err());
        }
    }
}

#[test]
fn catalog_has_one_release_per_revision() {
    assert_eq!(catalog::find(RELEASE_1_1.version), Some(&RELEASE_1_1));
    assert_eq!(catalog::find("latest"), None);
    assert_ne!(RELEASE.usb_revision, RELEASE_1_1.usb_revision);
}

/// Each release with its official and its pinned patched image.
fn images() -> Vec<(&'static Release, Vec<u8>, Vec<u8>)> {
    let Some(root) = std::env::var_os("XF1_TEST_FIRMWARE").map(PathBuf::from) else {
        eprintln!("\n*** SKIPPED: set XF1_TEST_FIRMWARE to test real firmware images ***\n");
        return vec![];
    };
    RELEASES
        .into_iter()
        .map(|release| {
            let folder = root.join(release.version);
            let read = |name: String| std::fs::read(folder.join(&name)).unwrap_or_else(|e| panic!("{name}: {e}"));
            let patched = release.filename.replace(".fot", "_usb-volume-v2.fot");
            (release, read(release.filename.into()), read(patched))
        })
        .collect()
}

#[test]
fn patches_are_byte_identical_to_the_reviewed_images() {
    for (release, stock, expected) in images() {
        let patched = fot::patch_volume(&stock).unwrap();
        assert!(patched == expected, "{}", release.version);
        assert_eq!(fot::sha256(&patched), release.patched_sha256);
        assert_eq!(fot::identify(&stock).unwrap(), (release, Kind::Official));
        assert_eq!(fot::identify(&patched).unwrap(), (release, Kind::Patched));
        assert!(fot::patch_volume(&patched).is_err());
    }
}

#[test]
fn unmodified_rebuild_is_identical() {
    for (_, stock, patched) in images() {
        for image in [stock, patched] {
            let decoded = fot::validate(&image, None).unwrap();
            assert!(fot::rebuild(&image, &decoded, &decoded.app).unwrap() == image);
        }
    }
}

#[test]
fn only_the_reviewed_application_bytes_change() {
    for (release, stock, patched) in images() {
        let (a, b) = (fot::validate(&stock, None).unwrap(), fot::validate(&patched, None).unwrap());
        let build = feedback::BUILDS.iter().find(|b| b.internal_version == release.internal_version).unwrap();
        let changed: Vec<usize> = (0..a.app.len()).filter(|&i| a.app[i] != b.app[i]).collect();
        let (count, volume) = if release == &RELEASE { (709, 0xC306) } else { (646, 0xCEDA) };
        assert_eq!(changed.len(), count);
        assert!(changed.iter().all(|i| build.patches.iter().any(|p| (p.offset..p.offset + p.code.len()).contains(i))));
        assert_eq!(b.app[volume], 3);
        assert!(a.resources == b.resources && a.boot == b.boot);
    }
}

#[test]
fn corruption_is_rejected() {
    for (_, stock, patched) in images() {
        let tail = stock.len() - fot::TAIL_SIZE;
        let res = fot::validate(&stock, None).unwrap().res.offset;
        for offset in [0x20, 0xE00, res, tail - 0x1F0, tail + 0x40, tail + 0x600, tail + 0x10F, tail + 0xFF] {
            let mut data = patched.clone();
            data[offset] ^= 1;
            assert!(fot::validate(&data, None).is_err(), "{offset:#x}");
            assert!(fot::identify(&data).is_err(), "{offset:#x}");
        }
        // The allowlist catches a flip anywhere.
        for offset in (0..patched.len()).step_by(99_991) {
            let mut data = patched.clone();
            data[offset] ^= 0x80;
            assert!(fot::identify(&data).is_err(), "{offset:#x}");
        }
        assert!(fot::identify(&patched[..patched.len() - 512]).is_err());
    }
}

#[test]
fn inner_corruption_is_rejected_even_with_fresh_outer_checksums() {
    for (_, stock, patched) in images() {
        let tail = stock.len() - fot::TAIL_SIZE;
        for offset in [0xE00, 0xCF8, tail + 0x40, tail + 0x600, tail - 0x400] {
            let mut data = patched.clone();
            data[offset] ^= 1;
            for (i, checksum) in fot::container_checksums(&data).into_iter().enumerate() {
                put_u16(&mut data, 0x38 + i * 2, checksum);
            }
            let header = crc16(&data[..0xFE], 0xFFFF);
            put_u16(&mut data, 0xFE, header);
            data.copy_within(..512, tail - 512);
            assert!(fot::validate(&data, None).is_err(), "{offset:#x}");
        }
    }
}

#[test]
fn changed_caves_and_hooks_are_refused() {
    for (release, stock, _) in images() {
        let app = fot::validate(&stock, None).unwrap().app;
        let build = feedback::BUILDS.iter().find(|b| b.internal_version == release.internal_version).unwrap();
        let caves = build.caves.iter().flat_map(|&(start, end)| [start, end - 1]);
        for offset in caves.chain(build.patches.iter().map(|p| p.offset)) {
            let mut app = app.clone();
            app[offset] ^= 1;
            assert!(fot::apply_volume_patch(&app, release.internal_version).is_err(), "{offset:#x}");
        }
    }
}

#[test]
fn each_action_accepts_only_its_own_image() {
    for (release, stock, patched) in images() {
        let firmware = |bytes: &Vec<u8>, version: &str| Firmware { bytes: bytes.clone(), version: version.into() };
        check(Action::Restore, &firmware(&stock, release.version)).unwrap();
        check(Action::Flash, &firmware(&patched, release.version)).unwrap();
        assert!(check(Action::Flash, &firmware(&stock, release.version)).is_err());
        assert!(check(Action::Restore, &firmware(&patched, release.version)).is_err());
        assert!(check(Action::Flash, &firmware(&patched, "0.0")).is_err());
    }
}

/// Lists USB devices without opening any; with an XF1 plugged in, reads its identity.
#[test]
#[ignore = "touches real USB"]
fn discovers() {
    println!("{:?}", PLUGIN.discover().unwrap());
    PLUGIN.forget();
    PLUGIN.discover().unwrap();
}

/// Run with HOME set to a scratch folder.
#[test]
#[ignore = "downloads from Creative"]
fn downloads_and_prepares() {
    for action in [Action::Flash, Action::Restore, Action::Flash] {
        let firmware = PLUGIN.prepare(action, &|text| println!("{text}")).unwrap();
        check(action, &firmware).unwrap();
        println!("{} {}", firmware.version, fot::sha256(&firmware.bytes));
    }
    println!("{}", firmob_plugin::firmware_dir(ID).display());
}

/// Reads "crypt|crc16|crc32|validate <key> <hex>" lines from XF1_CROSS_CHECK, answers on stdout.
#[test]
#[ignore = "used by the Python cross-check"]
fn cross_check() {
    let path = std::env::var("XF1_CROSS_CHECK").unwrap();
    let mut out = String::new();
    for line in std::fs::read_to_string(&path).unwrap().lines() {
        let mut words = line.split(' ');
        let (op, key, hex) = (words.next().unwrap(), words.next().unwrap(), words.next().unwrap());
        let key: u32 = key.parse().unwrap();
        let data = if op == "validate" {
            std::fs::read(hex).unwrap()
        } else {
            (0..hex.len()).step_by(2).map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap()).collect()
        };
        out += &match op {
            "crypt" => crypt(&data, key).iter().map(|b| format!("{b:02x}")).collect(),
            "crc16" => crc16(&data, key as u16).to_string(),
            "crc32" => format::crc32(&data).to_string(),
            _ => fot::validate(&data, None).map_or_else(|e| e, |d| format!("{} {}", fot::sha256(&d.app), fot::sha256(&d.resources))),
        };
        out += "\n";
    }
    std::fs::write(path + ".out", out).unwrap();
}
