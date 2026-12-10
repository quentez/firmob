//! Runs one plugin's `install`, then exits. The app starts it as administrator when the
//! plugin needs that. It knows nothing about any device.
//!
//! Usage: firmob-flash <plugin> <flash|restore> <image> <version> <serial> <socket> <lock>
//!
//! It tells the app how it goes over the Unix socket, one line at a time: `started`,
//! `progress 0.42`, `log <line>`, then `done` or `failed <touched|untouched> <why>`.
//! Once it has started, nothing on the app's side can interrupt it.

use firmob_plugin::{Action, Firmware, Report};
use std::fs::{File, OpenOptions, TryLockError};
use std::io::{Read, Write};
use std::os::unix::{fs::OpenOptionsExt, net::UnixStream};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::process::{Command, ExitCode};
use std::time::Duration;

struct Channel {
    stream: Option<UnixStream>,
    touched: bool,
}

impl Channel {
    fn send(&mut self, line: &str) {
        let line = line.replace(['\n', '\r'], " ") + "\n";
        // The app may be gone or stuck. The install goes on without it.
        if let Some(stream) = &mut self.stream
            && stream.write_all(line.as_bytes()).is_err()
        {
            self.stream = None;
        }
    }
}

impl Report for Channel {
    fn progress(&mut self, fraction: f64) {
        self.touched = true;
        self.send(&format!("progress {fraction:.4}"));
    }
    fn log(&mut self, line: &str) {
        self.send(&format!("log {line}"));
    }
}

/// Ignore what could stop the transfer: signals, and output to a terminal that went away.
fn shield() -> std::io::Result<()> {
    use std::os::fd::AsRawFd;
    let null = OpenOptions::new().read(true).write(true).open("/dev/null")?;
    // SAFETY: plain libc calls on valid descriptors, before any thread starts.
    unsafe {
        for signal in [libc::SIGHUP, libc::SIGINT, libc::SIGTERM, libc::SIGPIPE] {
            libc::signal(signal, libc::SIG_IGN);
        }
        for descriptor in 0..=2 {
            libc::dup2(null.as_raw_fd(), descriptor);
        }
    }
    Ok(())
}

/// The lock stays held until the returned file is dropped.
fn lock(path: &str) -> Result<File, String> {
    let file = OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW).open(path)
        .map_err(|e| format!("Could not open the update lock: {e}"))?;
    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(TryLockError::WouldBlock) => Err("Another firmware update is already running.".into()),
        Err(TryLockError::Error(e)) => Err(format!("Could not take the update lock: {e}")),
    }
}

fn run(arguments: &[String], channel: &mut Channel) -> Result<(), String> {
    let [plugin, action, image, version, serial, _, lock_path] = arguments else { unreachable!() };
    let _lock = lock(lock_path)?;
    // Keep the Mac awake for as long as this process lives.
    let _ = Command::new("/usr/bin/caffeinate").args(["-ims", "-w", &std::process::id().to_string()]).spawn();
    let plugin = firmob_registry::find(plugin).ok_or("This device is not supported.")?;
    let action = Action::parse(action).ok_or("Unknown action.")?;
    let mut bytes = Vec::new();
    File::open(image).and_then(|f| f.take(256 << 20).read_to_end(&mut bytes))
        .map_err(|e| format!("Could not read the firmware: {e}"))?;
    let firmware = Firmware { bytes, version: version.clone() };
    channel.send("started");
    catch_unwind(AssertUnwindSafe(|| plugin.install(action, &firmware, serial, channel)))
        .unwrap_or_else(|_| Err("The installer hit an internal error.".into()))
}

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    if arguments.len() != 7 {
        eprintln!("usage: firmob-flash <plugin> <flash|restore> <image> <version> <serial> <socket> <lock>");
        return ExitCode::from(2);
    }
    let Ok(stream) = UnixStream::connect(&arguments[5]) else { return ExitCode::from(3) };
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
    if shield().is_err() {
        return ExitCode::from(4);
    }
    let mut channel = Channel { stream: Some(stream), touched: false };
    match run(&arguments, &mut channel) {
        Ok(()) => {
            channel.send("done");
            ExitCode::SUCCESS
        }
        Err(why) => {
            let touched = if channel.touched { "touched" } else { "untouched" };
            channel.send(&format!("failed {touched} {why}"));
            ExitCode::FAILURE
        }
    }
}
