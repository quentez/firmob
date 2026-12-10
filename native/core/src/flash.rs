//! Starts firmob-flash, as administrator when the device needs it, and follows its progress.
use crate::engine::{Phase, Shared, lock_path};
use firmob_plugin::{Action, Firmware, Info, support_dir};
use std::fs::{self, DirBuilder, File};
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::{ffi::OsStrExt, fs::DirBuilderExt, net::UnixListener, process::CommandExt};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[derive(Debug)]
pub enum Failure {
    /// The person declined the password prompt.
    Cancelled,
    Failed { why: String, touched: bool },
}

impl Failure {
    pub fn before(why: impl Into<String>) -> Failure {
        Failure::Failed { why: why.into(), touched: false }
    }
}

/// A private directory, removed when dropped.
struct Scratch(PathBuf);
impl Scratch {
    fn new(stamp: u128) -> std::io::Result<Scratch> {
        // /private/tmp keeps the socket's path under the system's limit (104 bytes).
        let path = PathBuf::from(format!("/private/tmp/firmob-{}-{stamp}", std::process::id()));
        DirBuilder::new().mode(0o700).create(&path)?; // Fails if it exists.
        Ok(Scratch(path))
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn program() -> Result<PathBuf, Failure> {
    #[cfg(feature = "demo")]
    if let Some(path) = std::env::var_os("FIRMOB_FLASH") {
        return Ok(path.into());
    }
    let path = std::env::current_exe().ok()
        .and_then(|exe| Some(exe.parent()?.parent()?.join("Helpers/firmob/firmob-flash")));
    path.filter(|p| p.is_file()).ok_or_else(|| Failure::before("Part of Firmob is missing. Reinstall the app."))
}

/// `text` as one word of a shell command.
fn quoted(text: &[u8]) -> String {
    format!("'{}'", String::from_utf8_lossy(text).replace('\'', r"'\''"))
}

fn command(info: &Info, program: &Path, arguments: &[&std::ffi::OsStr]) -> Command {
    if !info.needs_root {
        let mut command = Command::new(program);
        command.args(arguments);
        return command;
    }
    let words = std::iter::once(program.as_os_str()).chain(arguments.iter().copied());
    let line = words.map(|w| quoted(w.as_bytes())).collect::<Vec<_>>().join(" ");
    let mut command = Command::new("/usr/bin/osascript");
    // The command is an argument of the script, so it is never part of its source.
    for source in ["on run argv",
        "do shell script (item 1 of argv) with prompt (item 2 of argv) with administrator privileges",
        "end run"] {
        command.arg("-e").arg(source);
    }
    command.arg(line).arg(format!("Firmob needs your password to update the firmware on your {}.", info.name));
    command
}

fn said(child: &mut Child) -> String {
    let mut text = String::new();
    if let Some(mut errors) = child.stderr.take() {
        let _ = errors.read_to_string(&mut text);
    }
    text.trim().into()
}

pub(crate) fn run(info: &Info, action: Action, firmware: &Firmware, serial: &str, shared: &Shared) -> Result<(), Failure> {
    let wrong = |what: &'static str| move |e: std::io::Error| Failure::before(format!("{what}: {e}"));
    let program = program()?;
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis();
    let scratch = Scratch::new(stamp).map_err(wrong("Could not prepare the installer"))?;
    let (image, socket) = (scratch.0.join("image"), scratch.0.join("socket"));
    fs::write(&image, &firmware.bytes).map_err(wrong("Could not save the firmware"))?;
    let listener = UnixListener::bind(&socket).map_err(wrong("Could not prepare the installer"))?;
    listener.set_nonblocking(true).map_err(wrong("Could not prepare the installer"))?;
    let logs = support_dir().join("logs");
    fs::create_dir_all(&logs).map_err(wrong("Could not create the log"))?;
    let log_path = logs.join(format!("{}-{}-{stamp}.log", info.id, action.name()));
    let mut log = File::create_new(&log_path).map_err(wrong("Could not create the log"))?;

    let lock = lock_path();
    let arguments = [info.id.as_ref(), action.name().as_ref(), image.as_os_str(), firmware.version.as_ref(),
        serial.as_ref(), socket.as_os_str(), lock.as_os_str()];
    let mut child = command(info, &program, &arguments)
        .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped())
        .process_group(0) // Quitting the app must not signal it.
        .spawn().map_err(wrong("Could not start the installer"))?;

    let stream = loop {
        match listener.accept() {
            Ok((stream, _)) => break stream,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {}
            Err(e) => return Err(Failure::before(format!("Could not reach the installer: {e}"))),
        }
        if let Ok(Some(_)) = child.try_wait() {
            let said = said(&mut child);
            // osascript's "User canceled."
            if said.contains("(-128)") {
                return Err(Failure::Cancelled);
            }
            return Err(Failure::before(format!("The installer could not start. {said}").trim().to_string()));
        }
        thread::sleep(Duration::from_millis(100));
    };
    // Reap it whenever it ends, after the socket's last word.
    thread::spawn(move || child.wait());
    stream.set_nonblocking(false).map_err(wrong("Could not reach the installer"))?;
    shared.job(|job| job.log = log_path.to_string_lossy().into());

    let (mut started, mut touched, mut shown) = (false, false, -1);
    for line in BufReader::new(stream).lines() {
        let Ok(line) = line else { break };
        let (word, rest) = line.split_once(' ').unwrap_or((&line, ""));
        match word {
            "log" => {
                let _ = writeln!(log, "{rest}");
            }
            "started" => {
                started = true;
                shared.job(|job| job.phase = Phase::Writing);
            }
            "progress" => {
                touched = true;
                let percent = (rest.parse::<f64>().unwrap_or(0.0) * 100.0) as i32;
                if percent != shown {
                    shown = percent;
                    shared.job(|job| {
                        job.progress = f64::from(percent) / 100.0;
                        job.touched = true;
                    });
                }
            }
            "done" => return Ok(()),
            "failed" => {
                let (how, why) = rest.split_once(' ').unwrap_or((rest, ""));
                let _ = writeln!(log, "failed: {why}");
                return Err(Failure::Failed { why: why.into(), touched: touched || how == "touched" });
            }
            _ => {}
        }
    }
    // It vanished without a verdict: assume the worst.
    Err(Failure::Failed { why: "The installer stopped unexpectedly.".into(), touched: touched || started })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shell_words_survive_quoting() {
        let text = "a 'b' $(c) \"d\" \\";
        let out = Command::new("/bin/sh").arg("-c").arg(format!("printf %s {}", quoted(text.as_bytes()))).output().unwrap();
        assert_eq!(String::from_utf8(out.stdout).unwrap(), text);
    }
}
