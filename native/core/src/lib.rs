//! The engine inside the app: a background thread that watches for devices and runs
//! updates, and the state the screens draw. `ffi` is how Swift calls it.
mod engine;
mod ffi;
mod flash;
pub use engine::{Engine, Job, Phase, Row, State};
