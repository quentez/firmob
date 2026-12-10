//! The real engine and firmob-flash, with the demo device. Run by tools/test.sh, which sets
//! HOME to a scratch folder and FIRMOB_FLASH to a demo build of firmob-flash.
#![cfg(feature = "demo")]
use firmob_core::*;
use std::{fs, thread::sleep, time::{Duration, Instant}};

fn device(words: &str) {
    fs::create_dir_all(firmob_plugin::support_dir()).unwrap();
    fs::write(firmob_plugin::support_dir().join("demo.txt"), words).unwrap();
}
fn until(engine: &Engine, what: &str, test: impl Fn(&State) -> bool) -> State {
    let end = Instant::now() + Duration::from_secs(20);
    loop {
        let state = engine.state();
        if test(&state) { return state; }
        assert!(Instant::now() < end, "timed out: {what}: {state:?}");
        sleep(Duration::from_millis(10));
    }
}
fn demo(state: &State) -> &Row {
    state.devices.iter().find(|d| d.plugin == "demo").unwrap()
}
fn ends(engine: &Engine, action: &str) -> Job {
    assert!(engine.start("demo", "demo", action, "DEMO-1"));
    assert!(!engine.start("demo", "demo", action, "DEMO-1"), "a second start is refused");
    engine.dismiss();
    assert!(engine.state().job.running(), "a running job cannot be dismissed");
    until(engine, "end", |s| !s.job.running()).job
}

#[test]
fn updates() {
    assert!(std::env::var_os("FIRMOB_FLASH").is_some(), "run tools/test.sh");
    device("");
    let engine = Engine::open(|| {});
    until(&engine, "found", |s| s.ready && demo(s).connected);
    assert!(!engine.start("x", "nope", "flash", "S") && !engine.start("x", "demo", "erase", "S") && !engine.start("x", "demo", "flash", ""));

    let job = ends(&engine, "flash");
    assert_eq!((job.phase, job.progress), (Phase::Done, 1.0));
    assert!(fs::read_to_string(&job.log).unwrap().contains("step 100"));
    assert!(demo(&engine.state()).custom);
    let job = ends(&engine, "restore");
    assert_eq!(job.phase, Phase::Done);
    assert!(!demo(&engine.state()).custom);

    device("fail-before");
    let job = ends(&engine, "flash");
    assert_eq!((job.phase, job.touched), (Phase::Failed, false));
    device("fail-during");
    let job = ends(&engine, "flash");
    assert_eq!((job.phase, job.touched), (Phase::Failed, true));
    engine.dismiss();
    assert_eq!(engine.state().job, Job::default());

    device("absent");
    until(&engine, "gone", |s| !demo(s).connected);
    let job = ends(&engine, "flash");
    assert_eq!((job.phase, job.touched), (Phase::Failed, false));
}
