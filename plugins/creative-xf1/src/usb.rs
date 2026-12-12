//! USB mass-storage transport. Nothing is written during discovery.
//! Detaching the macOS driver (`detach`) needs root.

use crate::format::u32_at;
use firmob_plugin::Report;
use rusb::{Device, DeviceHandle, GlobalContext, LogCallbackMode, LogLevel, TransferType, UsbContext};
use serde_json::json;
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

static MESSAGES: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Keeps libusb's warnings and errors, for `messages`.
pub fn capture_messages() {
    let mut context = GlobalContext::default();
    context.set_log_level(LogLevel::Info);
    context.set_log_callback(
        Box::new(|_, message| {
            let mut kept = MESSAGES.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            if kept.len() < 200 {
                kept.push(message.trim_end().to_string());
            }
        }),
        LogCallbackMode::Context,
    );
}

/// What libusb said since `capture_messages`.
pub fn messages() -> Vec<String> {
    std::mem::take(&mut *MESSAGES.lock().unwrap_or_else(std::sync::PoisonError::into_inner))
}

const VID: u16 = 0x041E;
const PID: u16 = 0x32B9;
const FLASH_CDB: &[u8] = &[0xF0, 0x21, 0, 0, 0, 0, 0, 0, 0, 0];
const INQUIRY_CDB: &[u8] = &[0x12, 0, 0, 0, 0x24, 0];
const CHUNK: usize = 512;
const OUT: u8 = 0x01;
const IN: u8 = 0x81;
const TIMEOUT: Duration = Duration::from_secs(5);
/// macOS takes the released driver down in the background, and refuses a claim until it is
/// gone ("out of resources"): claims are retried for this long, every `CLAIM_RETRY`.
const CLAIM_WAIT: Duration = Duration::from_secs(3);
const CLAIM_RETRY: Duration = Duration::from_millis(100);
/// The firmware reboots just after acknowledging its last chunk; let it finish first.
pub const SETTLE: Duration = Duration::from_secs(3);

#[derive(Clone, Debug)]
pub struct UsbError {
    message: String,
    /// The device is no longer there.
    gone: bool,
    /// macOS may allow it a moment later ("out of resources" is libusb's Other).
    passing: bool,
}

impl From<rusb::Error> for UsbError {
    fn from(error: rusb::Error) -> UsbError {
        UsbError {
            message: error.to_string(),
            gone: error == rusb::Error::NoDevice,
            passing: matches!(error, rusb::Error::Other | rusb::Error::Busy),
        }
    }
}

impl From<UsbError> for String {
    fn from(error: UsbError) -> String {
        error.message
    }
}

/// What a transfer needs from a device, so that tests can stand in for one.
pub trait Link {
    fn write(&mut self, endpoint: u8, data: &[u8]) -> Result<usize, UsbError>;
    fn read(&mut self, endpoint: u8, length: usize) -> Result<Vec<u8>, UsbError>;
    fn check_interface(&mut self) -> Result<(), String>;
    fn driver_active(&mut self) -> Result<bool, UsbError>;
    fn detach(&mut self) -> Result<(), UsbError>;
    fn attach(&mut self) -> Result<(), UsbError>;
    fn claim(&mut self) -> Result<(), UsbError>;
    fn release(&mut self) -> Result<(), UsbError>;
}

// --- Discovery ---------------------------------------------------------------

pub type Xf1 = Device<GlobalContext>;

/// One connection of one device: bus, address and USB revision.
pub type Connection = (u8, u8, (u8, u8, u8));

pub struct Found {
    pub connection: Connection,
    pub device: Xf1,
}

/// Connected XF1s, without opening any.
pub fn find() -> Result<Vec<Found>, String> {
    let devices = rusb::devices().map_err(|error| format!("Could not list USB devices: {error}"))?;
    Ok(devices
        .iter()
        .filter_map(|device| {
            let descriptor = device.device_descriptor().ok()?;
            let version = descriptor.device_version();
            (descriptor.vendor_id() == VID && descriptor.product_id() == PID).then(|| Found {
                connection: (
                    device.bus_number(),
                    device.address(),
                    (version.major(), version.minor(), version.sub_minor()),
                ),
                device,
            })
        })
        .collect())
}

fn open_with_serial(device: &Xf1) -> Result<(DeviceHandle<GlobalContext>, String), String> {
    let read = || -> Result<_, rusb::Error> {
        let handle = device.open()?;
        let descriptor = device.device_descriptor()?;
        let language = *handle.read_languages(TIMEOUT)?.first().ok_or(rusb::Error::BadDescriptor)?;
        let serial = handle.read_serial_number_string(language, &descriptor, TIMEOUT)?;
        Ok((handle, serial))
    };
    let (handle, serial) = read().map_err(|error| {
        format!(
            "Could not read the XF1 USB identity (language/serial descriptor). No firmware was sent. \
             Reconnect USB or restart the speaker and try again. Original error: {error}"
        )
    })?;
    if serial.is_empty() {
        return Err("The XF1 returned no serial number; no firmware was sent.".into());
    }
    Ok((handle, serial))
}

pub fn read_serial(device: &Xf1) -> Result<String, String> {
    open_with_serial(device).map(|(_, serial)| serial)
}

/// Exactly one device with this serial. An unreadable one stops the search: it could be a duplicate.
fn select<T, D>(
    devices: impl IntoIterator<Item = D>,
    open: impl Fn(&D) -> Result<(T, String), String>,
    serial: &str,
) -> Result<T, String> {
    let mut matching = Vec::new();
    for device in devices {
        let (opened, found) = open(&device)?;
        if found == serial {
            matching.push(opened);
        }
    }
    match matching.len() {
        1 => Ok(matching.remove(0)),
        n => Err(format!("Expected one XF1 matching serial {serial:?}; found {n}")),
    }
}

pub fn open_speaker(serial: &str) -> Result<Speaker, String> {
    let handle = select(find()?, |found| open_with_serial(&found.device), serial)?;
    Ok(Speaker { handle })
}

pub struct AudioInterface<'a> {
    pub class: u8,
    pub subclass: u8,
    pub endpoints: u8,
    /// The class-specific descriptors.
    pub extra: &'a [u8],
}

/// Whether these interfaces are the patched firmware's. The patch advertises a master
/// volume control and adds an audio status endpoint.
pub fn patched<'a>(interfaces: impl IntoIterator<Item = AudioInterface<'a>>) -> bool {
    for interface in interfaces {
        if (interface.class, interface.subclass) != (1, 1) {
            continue;
        }
        let mut extra = interface.extra;
        while extra.len() > 2 && extra[0] > 2 {
            let (block, rest) = extra.split_at((extra[0] as usize).min(extra.len()));
            extra = rest;
            // CS_INTERFACE, FEATURE_UNIT, unit 2; bmaControls[0] bit 1 is volume.
            if block.len() > 6 && block[1..4] == [0x24, 0x06, 0x02] && block[6] & 2 != 0 {
                return interface.endpoints > 0;
            }
        }
    }
    false
}

pub fn is_patched(device: &Xf1) -> Result<bool, String> {
    let config = device
        .active_config_descriptor()
        .map_err(|error| format!("Could not read the XF1 USB configuration: {error}"))?;
    let descriptors: Vec<_> = config.interfaces().flat_map(|interface| interface.descriptors()).collect();
    Ok(patched(descriptors.iter().map(|d| AudioInterface {
        class: d.class_code(),
        subclass: d.sub_class_code(),
        endpoints: d.num_endpoints(),
        extra: d.extra(),
    })))
}

// --- A real speaker ------------------------------------------------------------

pub struct Speaker {
    handle: DeviceHandle<GlobalContext>,
}

impl Link for Speaker {
    fn write(&mut self, endpoint: u8, data: &[u8]) -> Result<usize, UsbError> {
        Ok(self.handle.write_bulk(endpoint, data, TIMEOUT)?)
    }

    fn read(&mut self, endpoint: u8, length: usize) -> Result<Vec<u8>, UsbError> {
        let mut data = vec![0; length];
        let count = self.handle.read_bulk(endpoint, &mut data, TIMEOUT)?;
        data.truncate(count);
        Ok(data)
    }

    fn check_interface(&mut self) -> Result<(), String> {
        let config = self
            .handle
            .device()
            .active_config_descriptor()
            .map_err(|error| format!("Could not read the XF1 USB configuration: {error}"))?;
        let interface = config
            .interfaces()
            .flat_map(|i| i.descriptors())
            .find(|d| (d.interface_number(), d.setting_number()) == (0, 0))
            .ok_or("The XF1 has no mass-storage interface")?;
        if (interface.class_code(), interface.sub_class_code(), interface.protocol_code()) != (8, 6, 80) {
            return Err("Unexpected mass-storage interface".into());
        }
        let mut endpoints: Vec<_> = interface
            .endpoint_descriptors()
            .map(|e| (e.address(), e.transfer_type() == TransferType::Bulk, e.max_packet_size()))
            .collect();
        endpoints.sort_unstable();
        if endpoints != [(OUT, true, 64), (IN, true, 64)] {
            return Err("Unexpected mass-storage endpoints".into());
        }
        Ok(())
    }

    fn driver_active(&mut self) -> Result<bool, UsbError> {
        Ok(self.handle.kernel_driver_active(0)?)
    }

    fn detach(&mut self) -> Result<(), UsbError> {
        Ok(self.handle.detach_kernel_driver(0)?)
    }

    fn attach(&mut self) -> Result<(), UsbError> {
        Ok(self.handle.attach_kernel_driver(0)?)
    }

    fn claim(&mut self) -> Result<(), UsbError> {
        Ok(self.handle.claim_interface(0)?)
    }

    fn release(&mut self) -> Result<(), UsbError> {
        Ok(self.handle.release_interface(0)?)
    }
}

// --- Bulk-only transport ---------------------------------------------------------

enum Data<'a> {
    Out(&'a [u8]),
    In(usize),
}

struct BulkOnly<'a> {
    link: &'a mut dyn Link,
    tag: u32,
}

impl BulkOnly<'_> {
    /// One SCSI command. Never retried: after any error the device's state is unknown.
    fn command(&mut self, cdb: &[u8], data: Data) -> Result<Vec<u8>, String> {
        self.tag = self.tag % u32::MAX + 1;
        let (length, flags) = match data {
            Data::Out(bytes) => (bytes.len(), 0),
            Data::In(length) => (length, 0x80),
        };
        let mut cbw = Vec::with_capacity(31);
        cbw.extend(0x4342_5355u32.to_le_bytes());
        cbw.extend(self.tag.to_le_bytes());
        cbw.extend((length as u32).to_le_bytes());
        cbw.extend([flags, 0, cdb.len() as u8]);
        cbw.extend(cdb);
        cbw.resize(31, 0);
        if self.link.write(OUT, &cbw)? != 31 {
            return Err("Short CBW write; transport state uncertain".into());
        }
        let result = match data {
            Data::Out(bytes) => {
                if self.link.write(OUT, bytes)? != length {
                    return Err("Short data write; no retry attempted".into());
                }
                Vec::new()
            }
            Data::In(length) => self.link.read(IN, length)?,
        };
        let csw = self.link.read(IN, 13)?;
        if csw.len() != 13 {
            return Err("Short CSW".into());
        }
        if u32_at(&csw, 0) != 0x5342_5355 || u32_at(&csw, 4) != self.tag {
            return Err("Invalid CSW signature/tag".into());
        }
        let (residue, status) = (u32_at(&csw, 8), csw[12]);
        if status != 0 || residue != 0 || matches!(data, Data::In(n) if n != result.len()) {
            return Err(format!("SCSI failure: status={status} residue={residue} received={}", result.len()));
        }
        Ok(result)
    }
}

fn note(report: &mut dyn Report, message: &str) {
    report.log(&json!({"event": "note", "message": message}).to_string());
}

/// Sends the whole image. The caller has validated it.
pub fn transfer(link: &mut dyn Link, payload: &[u8], report: &mut dyn Report, settle: Duration) -> Result<(), String> {
    if payload.is_empty() || !payload.len().is_multiple_of(CHUNK) {
        return Err("Firmware length must be a positive multiple of 512".into());
    }
    let (mut detached, mut claimed, mut complete) = (false, false, false);
    let result = attempt(link, payload, report, &mut detached, &mut claimed);
    if result.is_ok() {
        complete = true;
        note(report, "All chunks acknowledged. Firmware acceptance/boot still requires verification.");
        std::thread::sleep(settle);
    }
    cleanup(link, claimed, detached, complete, report);
    result
}

fn attempt(
    link: &mut dyn Link,
    payload: &[u8],
    report: &mut dyn Report,
    detached: &mut bool,
    claimed: &mut bool,
) -> Result<(), String> {
    link.check_interface()?;
    if link.driver_active()? {
        note(report, "Releasing the OS USB driver temporarily; audio may disconnect.");
        link.detach()?;
        *detached = true;
    }
    let mut tries = 1;
    while let Err(error) = link.claim() {
        if !error.passing || tries * CLAIM_RETRY >= CLAIM_WAIT {
            return Err(format!("Could not claim the XF1 USB interface: {}", error.message));
        }
        std::thread::sleep(CLAIM_RETRY);
        tries += 1;
    }
    if tries > 1 {
        note(report, &format!("USB interface claimed after {tries} tries."));
    }
    *claimed = true;
    link.check_interface()?;
    let mut transport = BulkOnly { link, tag: 0 };
    let inquiry = transport.command(INQUIRY_CDB, Data::In(36))?;
    let field = |range: std::ops::Range<usize>| inquiry[range].trim_ascii_end();
    if field(8..16) != b"Generic" || field(16..32) != b"Masstorage" {
        return Err(format!("Unexpected INQUIRY response: {inquiry:02x?}"));
    }
    note(report, "INQUIRY passed: Generic / Masstorage. USB transport accessible.");
    for (index, chunk) in payload.chunks(CHUNK).enumerate() {
        let offset = index * CHUNK;
        let mut record = json!({"time": now(), "offset": offset, "length": CHUNK, "state": "sending"});
        report.log(&record.to_string());
        if index == 0 {
            report.progress(0.0);
        }
        if let Err(error) = transport.command(FLASH_CDB, Data::Out(chunk)) {
            record["state"] = "uncertain".into();
            record["error"] = error.as_str().into();
            report.log(&record.to_string());
            return Err(format!(
                "Transfer stopped at {offset:#x}; no retry. Inspect device state before restarting. ({error})"
            ));
        }
        record["state"] = "transport_acknowledged".into();
        report.log(&record.to_string());
        report.progress((offset + CHUNK) as f64 / payload.len() as f64);
    }
    Ok(())
}

fn cleanup(link: &mut dyn Link, claimed: bool, detached: bool, complete: bool, report: &mut dyn Report) {
    let mut disconnected = false;
    let mut check = |action: &str, result: Result<(), UsbError>, report: &mut dyn Report| {
        if let Err(error) = result {
            if error.gone {
                disconnected = true;
                if complete {
                    return disconnected;
                }
            }
            note(report, &format!("{action}: {}", error.message));
        }
        disconnected
    };
    if claimed {
        let gone = check("Interface release", link.release(), report);
        // A reboot invalidates this handle, so its driver cannot be reattached; macOS
        // attaches one to the device that comes back.
        if detached && !gone {
            check("Driver reattach", link.attach(), report);
        }
    } else if detached {
        check("Driver reattach", link.attach(), report);
    }
    if disconnected && complete {
        note(report, "USB disconnected after transfer, as expected during reboot.");
    }
}

/// UTC, as "2026-12-10T14:03:00.123456+00:00".
fn now() -> String {
    let elapsed = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    let seconds = elapsed.as_secs();
    let (days, rest) = ((seconds / 86400) as i64, seconds % 86400);
    // Days to a civil date: Howard Hinnant's algorithm.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{:06}+00:00",
        rest / 3600,
        rest / 60 % 60,
        rest % 60,
        elapsed.subsec_micros()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Fake {
        writes: Vec<(u8, Vec<u8>)>,
        calls: Vec<&'static str>,
        status: u8,
        residue: u32,
        tag_delta: u32,
        bad_signature: bool,
        short_cbw: bool,
        short_data: bool,
        short_csw: bool,
        write_error: bool,
        wrong_inquiry: bool,
        /// Faults start at this many chunks.
        after: usize,
        no_driver: bool,
        bad_interface_on: Option<usize>,
        checks: usize,
        detach_error: Option<UsbError>,
        claim_error: Option<UsbError>,
        /// Claims refused before one succeeds.
        claim_refusals: usize,
        release_error: Option<UsbError>,
        attach_error: Option<UsbError>,
        tag: u32,
    }

    impl Fake {
        fn faulty(&self) -> bool {
            self.writes.iter().filter(|(_, d)| d.len() == CHUNK).count() >= self.after
                && self.writes.last().is_some_and(|(_, d)| d.len() == CHUNK || d[15] == FLASH_CDB[0])
        }
    }

    impl Link for Fake {
        fn write(&mut self, endpoint: u8, data: &[u8]) -> Result<usize, UsbError> {
            self.writes.push((endpoint, data.to_vec()));
            if data.len() == 31 {
                self.tag = u32_at(data, 4);
                return Ok(31 - usize::from(self.short_cbw && self.faulty()));
            }
            if self.write_error && self.faulty() {
                return Err(gone());
            }
            Ok(data.len() - usize::from(self.short_data && self.faulty()))
        }
        fn read(&mut self, _: u8, length: usize) -> Result<Vec<u8>, UsbError> {
            if length == 36 {
                let name = if self.wrong_inquiry { b"Other           " } else { b"Masstorage      " };
                return Ok([&[0; 8][..], b"Generic ", name, b"1.00"].concat());
            }
            let bad = self.faulty();
            let pick = |value: u32| if bad { value } else { 0 };
            let mut csw = Vec::new();
            csw.extend((0x5342_5355 + u32::from(bad && self.bad_signature)).to_le_bytes());
            csw.extend((self.tag + pick(self.tag_delta)).to_le_bytes());
            csw.extend(pick(self.residue).to_le_bytes());
            csw.push(pick(self.status as u32) as u8);
            if bad && self.short_csw {
                csw.pop();
            }
            Ok(csw)
        }
        fn check_interface(&mut self) -> Result<(), String> {
            self.checks += 1;
            if self.bad_interface_on == Some(self.checks) { Err("Unexpected".into()) } else { Ok(()) }
        }
        fn driver_active(&mut self) -> Result<bool, UsbError> {
            Ok(!self.no_driver)
        }
        fn detach(&mut self) -> Result<(), UsbError> {
            self.calls.push("detach");
            self.detach_error.clone().map_or(Ok(()), Err)
        }
        fn attach(&mut self) -> Result<(), UsbError> {
            self.calls.push("attach");
            self.attach_error.clone().map_or(Ok(()), Err)
        }
        fn claim(&mut self) -> Result<(), UsbError> {
            self.calls.push("claim");
            if self.claim_refusals > 0 {
                self.claim_refusals -= 1;
                return Err(rusb::Error::Other.into());
            }
            self.claim_error.clone().map_or(Ok(()), Err)
        }
        fn release(&mut self) -> Result<(), UsbError> {
            self.calls.push("release");
            self.release_error.clone().map_or(Ok(()), Err)
        }
    }

    #[derive(Default)]
    struct Recorder {
        progress: Vec<f64>,
        lines: Vec<String>,
    }
    impl Report for Recorder {
        fn progress(&mut self, fraction: f64) {
            self.progress.push(fraction);
        }
        fn log(&mut self, line: &str) {
            serde_json::from_str::<serde_json::Value>(line).expect("log lines are JSON");
            self.lines.push(line.into());
        }
    }
    impl Recorder {
        fn text(&self) -> String {
            self.lines.join("\n")
        }
    }

    fn gone() -> UsbError {
        rusb::Error::NoDevice.into()
    }
    fn denied() -> UsbError {
        rusb::Error::Access.into()
    }
    fn run(fake: &mut Fake, size: usize) -> (Result<(), String>, Recorder) {
        let mut report = Recorder::default();
        let payload: Vec<u8> = (0..size).map(|i| (i / CHUNK) as u8).collect();
        (transfer(fake, &payload, &mut report, Duration::ZERO), report)
    }
    fn cbw(tag: u32, length: u32, flags: u8, cdb: &[u8]) -> Vec<u8> {
        let mut data = [b"USBC".as_slice(), &tag.to_le_bytes(), &length.to_le_bytes(), &[flags, 0, cdb.len() as u8], cdb].concat();
        data.resize(31, 0);
        data
    }

    #[test]
    fn frames_inquiry_then_each_chunk() {
        let mut fake = Fake::default();
        let (result, report) = run(&mut fake, 1024);
        result.unwrap();
        assert_eq!(
            fake.writes,
            [
                (1, cbw(1, 36, 0x80, INQUIRY_CDB)),
                (1, cbw(2, 512, 0, FLASH_CDB)),
                (1, vec![0; 512]),
                (1, cbw(3, 512, 0, FLASH_CDB)),
                (1, vec![1; 512]),
            ]
        );
        assert_eq!(report.progress, [0.0, 0.5, 1.0]);
        assert_eq!(fake.calls, ["detach", "claim", "release", "attach"]);
        assert_eq!(fake.checks, 2);
        let states: Vec<_> = report.lines.iter().filter(|l| l.contains("offset")).map(|l| l.contains("sending")).collect();
        assert_eq!(states, [true, false, true, false]);
    }

    #[test]
    fn never_retries_and_stops_at_the_first_failure() {
        let faults: [fn(&mut Fake); 8] = [
            |f| f.status = 1,
            |f| f.status = 2,
            |f| f.residue = 512,
            |f| f.tag_delta = 1,
            |f| f.bad_signature = true,
            |f| f.short_data = true,
            |f| f.short_csw = true,
            |f| f.write_error = true,
        ];
        for (index, fault) in faults.iter().enumerate() {
            let mut fake = Fake { after: 2, ..Fake::default() };
            fault(&mut fake);
            let (result, report) = run(&mut fake, 5 * CHUNK);
            assert!(result.unwrap_err().contains("Transfer stopped at 0x200"), "fault {index}");
            // INQUIRY, and a command and its data for two chunks: nothing after the fault.
            assert_eq!(fake.writes.len(), 5, "fault {index}");
            assert_eq!(report.progress, [0.0, 0.2]);
            assert!(report.text().contains(r#""state":"uncertain""#));
            assert!(fake.calls.ends_with(&["release", "attach"]));
        }
    }

    #[test]
    fn short_command_write_stops_before_data() {
        let mut fake = Fake { short_cbw: true, ..Fake::default() };
        let (result, report) = run(&mut fake, CHUNK);
        assert!(result.unwrap_err().contains("Short CBW"));
        assert_eq!(fake.writes.len(), 2);
        assert_eq!(report.progress, [0.0]);
    }

    #[test]
    fn refusals_before_the_first_chunk_leave_the_device_untouched() {
        let cases: [(Fake, &[&str]); 5] = [
            (Fake { bad_interface_on: Some(1), ..Fake::default() }, &[]),
            (Fake { detach_error: Some(denied()), ..Fake::default() }, &["detach"]),
            (Fake { claim_error: Some(denied()), ..Fake::default() }, &["detach", "claim", "attach"]),
            (Fake { bad_interface_on: Some(2), ..Fake::default() }, &["detach", "claim", "release", "attach"]),
            (Fake { wrong_inquiry: true, ..Fake::default() }, &["detach", "claim", "release", "attach"]),
        ];
        for (mut fake, calls) in cases {
            let (result, report) = run(&mut fake, CHUNK);
            assert!(result.is_err());
            assert!(report.progress.is_empty());
            assert!(!fake.writes.iter().any(|(_, d)| d.len() == CHUNK || d[15] == FLASH_CDB[0]));
            assert_eq!(fake.calls, calls);
        }
    }

    #[test]
    fn retries_a_claim_while_the_driver_goes() {
        let mut fake = Fake { claim_refusals: 2, ..Fake::default() };
        let (result, report) = run(&mut fake, CHUNK);
        assert_eq!(result, Ok(()));
        assert_eq!(fake.calls[..4], ["detach", "claim", "claim", "claim"]);
        assert!(report.text().contains("claimed after 3 tries"));

        let mut fake = Fake { claim_refusals: 1000, ..Fake::default() };
        let (result, report) = run(&mut fake, CHUNK);
        assert!(result.unwrap_err().starts_with("Could not claim"));
        assert_eq!(fake.calls.iter().filter(|c| **c == "claim").count(), 30);
        assert_eq!(fake.calls.last(), Some(&"attach"));
        assert!(!fake.writes.iter().any(|(_, d)| d.len() == CHUNK));
        assert!(report.progress.is_empty());
    }

    #[test]
    fn rejects_bad_lengths_before_usb() {
        for size in [0, 511, 513] {
            let mut fake = Fake::default();
            assert!(run(&mut fake, size).0.is_err());
            assert!(fake.writes.is_empty() && fake.calls.is_empty());
        }
    }

    #[test]
    fn without_a_driver_nothing_is_detached() {
        let mut fake = Fake { no_driver: true, ..Fake::default() };
        run(&mut fake, CHUNK).0.unwrap();
        assert_eq!(fake.calls, ["claim", "release"]);
    }

    #[test]
    fn expected_disconnect_skips_the_stale_reattach() {
        let mut fake = Fake { release_error: Some(gone()), ..Fake::default() };
        let (result, report) = run(&mut fake, CHUNK);
        result.unwrap();
        assert_eq!(fake.calls, ["detach", "claim", "release"]);
        assert_eq!(report.text().matches("expected during reboot").count(), 1);
        assert!(!report.text().contains("Interface release"));
    }

    #[test]
    fn disconnect_during_reattach_is_also_expected() {
        let mut fake = Fake { attach_error: Some(gone()), ..Fake::default() };
        let (result, report) = run(&mut fake, CHUNK);
        result.unwrap();
        assert!(report.text().contains("expected during reboot"));
        assert!(!report.text().contains("Driver reattach"));
    }

    #[test]
    fn other_cleanup_errors_stay_visible() {
        let mut fake = Fake { release_error: Some(denied()), attach_error: Some(denied()), ..Fake::default() };
        let (result, report) = run(&mut fake, CHUNK);
        result.unwrap();
        assert!(report.text().contains("Interface release") && report.text().contains("Driver reattach"));
        assert!(!report.text().contains("expected during reboot"));
    }

    #[test]
    fn a_failed_transfer_does_not_call_a_disconnect_a_reboot() {
        let mut fake = Fake { short_data: true, release_error: Some(gone()), ..Fake::default() };
        let (result, report) = run(&mut fake, CHUNK);
        assert!(result.unwrap_err().contains("Transfer stopped"));
        assert!(report.text().contains("Interface release"));
        assert!(!report.text().contains("expected during reboot"));
        assert!(!fake.calls.contains(&"attach"));
    }

    #[test]
    fn selects_exactly_one_serial() {
        let open = |d: &(u8, Result<&str, &str>)| match d.1 {
            Ok(s) => Ok((d.0, s.to_string())),
            Err(e) => Err(e.to_string()),
        };
        assert_eq!(select([(1, Ok("other")), (2, Ok("target"))], open, "target"), Ok(2));
        assert!(select([(1, Ok("target")), (2, Ok("target"))], open, "target").unwrap_err().contains("found 2"));
        assert!(select([(1, Ok("other"))], open, "target").unwrap_err().contains("found 0"));
        assert_eq!(select([(1, Ok("target")), (2, Err("broken"))], open, "target"), Err("broken".into()));
    }

    #[test]
    fn detects_the_patch_from_descriptors() {
        // An input terminal, then feature unit 2, as the firmware sends them.
        let extra = |controls: u8| {
            let mut data = vec![0x0C, 0x24, 0x02, 1, 1, 1, 0, 2, 3, 0, 0, 0];
            data.extend([0x0A, 0x24, 0x06, 0x02, 1, 1, controls, 0, 0, 0]);
            data
        };
        let check = |controls, endpoints| {
            let extra = extra(controls);
            let other = AudioInterface { class: 8, subclass: 6, endpoints: 2, extra: &[] };
            let audio = AudioInterface { class: 1, subclass: 1, endpoints, extra: &extra };
            patched([other, audio])
        };
        assert!(check(3, 1));
        assert!(!check(1, 0));
        assert!(!check(1, 1));
        assert!(!check(3, 0)); // The older patch, without knob sync.
        assert!(!patched([AudioInterface { class: 1, subclass: 1, endpoints: 1, extra: &[0x0A, 0x24, 0x06] }]));
    }

    #[test]
    fn timestamps_are_iso_8601() {
        let time = now();
        assert_eq!(time.len(), 32);
        assert!(time.starts_with("20") && time.ends_with("+00:00"), "{time}");
    }
}
