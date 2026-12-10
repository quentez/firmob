//! The C interface modules/apple/Firmob.swift calls.
use crate::engine::Engine;
use std::ffi::{CStr, CString, c_char};
use std::sync::OnceLock;

static ENGINE: OnceLock<Engine> = OnceLock::new();

/// Starts the engine, once per process. `changed` may be called from any thread.
#[unsafe(no_mangle)]
pub extern "C" fn firmob_open(changed: extern "C" fn()) {
    ENGINE.get_or_init(|| Engine::open(move || changed()));
}

/// The state as JSON. Free it with `firmob_free`.
#[unsafe(no_mangle)]
pub extern "C" fn firmob_state() -> *mut c_char {
    let state = ENGINE.get().map(Engine::state).unwrap_or_default();
    let json = serde_json::to_string(&state).unwrap_or_default();
    CString::new(json).unwrap_or_default().into_raw()
}

/// # Safety
/// `text` came from `firmob_state` and is freed once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn firmob_free(text: *mut c_char) {
    if !text.is_null() {
        drop(unsafe { CString::from_raw(text) });
    }
}

/// # Safety
/// Every argument is a valid C string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn firmob_start(device_id: *const c_char, plugin: *const c_char, action: *const c_char, serial: *const c_char) -> bool {
    let text = |p| unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned();
    ENGINE.get().is_some_and(|e| e.start(&text(device_id), &text(plugin), &text(action), &text(serial)))
}

#[unsafe(no_mangle)]
pub extern "C" fn firmob_dismiss() {
    if let Some(engine) = ENGINE.get() {
        engine.dismiss();
    }
}
