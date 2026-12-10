use crate::flash::{self, Failure};
use firmob_plugin::{Action, Plugin, Unit, support_dir};
use serde::Serialize;
use std::collections::HashMap;
use std::fs::{self, File};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};

const POLL: Duration = Duration::from_millis(1500);

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Phase {
    #[default]
    Idle,
    Preparing,
    Authorizing,
    Writing,
    Restarting,
    Done,
    Failed,
    Cancelled,
}

/// The update under way, or how the last one ended.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Job {
    pub device_id: String,
    pub action: String,
    pub phase: Phase,
    pub progress: f64,
    pub status: String,
    /// Why it failed.
    pub message: String,
    /// Whether any firmware may have reached the device.
    pub touched: bool,
    /// The log file's path.
    pub log: String,
}

impl Job {
    pub fn running(&self) -> bool {
        matches!(self.phase, Phase::Preparing | Phase::Authorizing | Phase::Writing | Phase::Restarting)
    }
}

/// One line of the device list: a connected unit, or a supported device with none.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Row {
    pub id: String,
    pub plugin: String,
    pub name: String,
    pub vendor: String,
    pub model: String,
    pub image: String,
    pub custom_name: String,
    pub offered: String,
    pub improvements: Vec<String>,
    pub caution: String,
    pub hint: String,
    pub connected: bool,
    pub serial: String,
    pub version: String,
    pub custom: bool,
    pub error: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct State {
    /// False until the first look for devices ends.
    pub ready: bool,
    pub devices: Vec<Row>,
    pub job: Job,
}

struct Start {
    plugin: &'static dyn Plugin,
    action: Action,
    serial: String,
}

/// What both threads see.
pub(crate) struct Shared {
    state: Mutex<State>,
    changed: Box<dyn Fn() + Send + Sync>,
}

impl Shared {
    fn edit(&self, edit: impl FnOnce(&mut State)) {
        let mut state = self.state.lock().unwrap();
        let before = state.clone();
        edit(&mut state);
        let differs = *state != before;
        drop(state);
        if differs {
            (self.changed)();
        }
    }
    pub(crate) fn job(&self, edit: impl FnOnce(&mut Job)) {
        self.edit(|state| edit(&mut state.job));
    }
}

pub struct Engine {
    shared: Arc<Shared>,
    starts: mpsc::Sender<Start>,
}

impl Engine {
    /// Starts the background thread. `changed` is called, from any thread, whenever `state` differs.
    pub fn open(changed: impl Fn() + Send + Sync + 'static) -> Engine {
        let shared = Arc::new(Shared { state: Mutex::default(), changed: Box::new(changed) });
        let (starts, inbox) = mpsc::channel();
        let worker = Worker { plugins: firmob_registry::plugins(), units: HashMap::new(), shared: shared.clone() };
        thread::Builder::new().name("firmob".into()).spawn(move || worker.run(inbox)).expect("a thread");
        Engine { shared, starts }
    }

    pub fn state(&self) -> State {
        self.shared.state.lock().unwrap().clone()
    }

    /// Begins an update. False, and nothing happens, when one is already running or the
    /// request makes no sense.
    pub fn start(&self, device_id: &str, plugin: &str, action: &str, serial: &str) -> bool {
        let (Some(plugin), Some(action)) = (firmob_registry::find(plugin), Action::parse(action)) else { return false };
        let mut state = self.shared.state.lock().unwrap();
        if state.job.running() || serial.is_empty() {
            return false;
        }
        state.job = Job {
            device_id: device_id.into(),
            action: action.name().into(),
            phase: Phase::Preparing,
            status: "Getting ready…".into(),
            ..Job::default()
        };
        let sent = self.starts.send(Start { plugin, action, serial: serial.into() }).is_ok();
        if !sent {
            state.job = Job::default();
        }
        drop(state);
        (self.shared.changed)();
        sent
    }

    /// Forgets how the last update ended. Ignored during one.
    pub fn dismiss(&self) {
        self.shared.job(|job| {
            if !job.running() {
                *job = Job::default();
            }
        });
    }
}

pub(crate) fn lock_path() -> PathBuf {
    support_dir().join("update.lock")
}

/// Whether firmob-flash is writing: it can outlive the app that started it.
fn flashing() -> bool {
    fs::create_dir_all(support_dir()).ok();
    let Ok(file) = File::options().create(true).append(true).open(lock_path()) else { return false };
    matches!(file.try_lock(), Err(fs::TryLockError::WouldBlock))
}

struct Worker {
    plugins: Vec<&'static dyn Plugin>,
    units: HashMap<&'static str, Result<Vec<Unit>, String>>,
    shared: Arc<Shared>,
}

impl Worker {
    fn run(mut self, inbox: mpsc::Receiver<Start>) {
        loop {
            self.look();
            match inbox.recv_timeout(POLL) {
                Ok(start) => {
                    let outcome = self.update(&start);
                    self.look();
                    self.shared.job(|job| match outcome {
                        Ok(()) => job.phase = Phase::Done,
                        Err(Failure::Cancelled) => job.phase = Phase::Cancelled,
                        Err(Failure::Failed { why, touched }) => {
                            job.phase = Phase::Failed;
                            job.message = why;
                            job.touched |= touched;
                        }
                    });
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
            }
        }
    }

    /// Looks for devices, unless an installer is using USB.
    fn look(&mut self) {
        if !flashing() {
            for plugin in &self.plugins {
                self.units.insert(plugin.info().id, discover(*plugin));
            }
        }
        let rows = self.plugins.iter().flat_map(|p| rows(*p, self.units.get(p.info().id))).collect();
        self.shared.edit(|state| {
            state.ready = true;
            state.devices = rows;
        });
    }

    fn update(&self, start: &Start) -> Result<(), Failure> {
        let Start { plugin, action, serial } = start;
        let info = plugin.info();
        if flashing() {
            return Err(Failure::before("Another firmware update is already running."));
        }
        let unit = discover(*plugin).map_err(Failure::before)?.into_iter().find(|u| u.serial == *serial)
            .ok_or_else(|| Failure::before(format!("{} is no longer connected. {}", info.name, info.connect_hint)))?;
        if let Some(error) = unit.error {
            return Err(Failure::before(error));
        }
        let status = |text: &str| self.shared.job(|job| job.status = text.into());
        let firmware = catch_unwind(AssertUnwindSafe(|| plugin.prepare(*action, &status)))
            .unwrap_or_else(|_| Err("Preparing the firmware hit an internal error.".into()))
            .map_err(Failure::before)?;
        self.shared.job(|job| {
            job.status.clear();
            job.phase = if info.needs_root { Phase::Authorizing } else { Phase::Writing };
        });
        flash::run(&info, *action, &firmware, serial, &self.shared)?;
        self.shared.job(|job| {
            job.phase = Phase::Restarting;
            job.progress = 1.0;
        });

        // Wait for the restart, then read back what the device says it runs.
        let deadline = Instant::now() + Duration::from_secs(info.reboot_seconds);
        let mut seen = false;
        while Instant::now() < deadline {
            thread::sleep(Duration::from_secs(1));
            if flashing() {
                continue; // Still letting go of the device.
            }
            plugin.forget();
            let unit = discover(*plugin).ok().and_then(|units| units.into_iter().find(|u| u.serial == *serial));
            seen = unit.is_some();
            if unit.is_some_and(|unit| plugin.installed(*action, &firmware, &unit)) {
                return Ok(());
            }
        }
        Err(Failure::Failed {
            why: if seen {
                format!("The firmware was sent, but your {} doesn’t report it as installed. Turn the device off and on, then check again.", info.name)
            } else {
                format!("The firmware was sent, but your {} has not come back. Wait a minute, then disconnect its power and USB and reconnect them.", info.name)
            },
            touched: true,
        })
    }
}

fn discover(plugin: &dyn Plugin) -> Result<Vec<Unit>, String> {
    catch_unwind(AssertUnwindSafe(|| plugin.discover()))
        .unwrap_or_else(|_| Err("Looking for this device hit an internal error.".into()))
}

fn rows(plugin: &dyn Plugin, units: Option<&Result<Vec<Unit>, String>>) -> Vec<Row> {
    let info = plugin.info();
    let row = |index: usize, unit: Option<&Unit>, error: String| Row {
        id: if index == 0 { info.id.into() } else { format!("{}-{}", info.id, index + 1) },
        plugin: info.id.into(),
        name: info.name.into(),
        vendor: info.vendor.into(),
        model: info.model.into(),
        image: format!("assets/devices/{}.png", info.id),
        custom_name: info.custom_name.into(),
        offered: info.custom_version.into(),
        improvements: info.improvements.iter().map(|s| s.to_string()).collect(),
        caution: info.caution.into(),
        hint: info.connect_hint.into(),
        connected: unit.is_some(),
        serial: unit.map(|u| u.serial.clone()).unwrap_or_default(),
        version: unit.and_then(|u| u.version.clone()).unwrap_or_default(),
        custom: unit.is_some_and(|u| u.custom),
        error,
    };
    match units {
        Some(Ok(units)) if !units.is_empty() => {
            let mut units: Vec<&Unit> = units.iter().collect();
            units.sort_by(|a, b| a.serial.cmp(&b.serial));
            units.iter().enumerate().map(|(i, u)| row(i, Some(u), u.error.clone().unwrap_or_default())).collect()
        }
        Some(Err(error)) => vec![row(0, None, error.clone())],
        _ => vec![row(0, None, String::new())],
    }
}
