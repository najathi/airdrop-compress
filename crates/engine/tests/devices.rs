//! Two computers on one network, each with the whole engine.

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use dropfold_core::settings::Format;
use dropfold_engine::engine::{Engine, State};
use dropfold_engine::paths::Paths;
use dropfold_sync::{Pairing, Reach};
use serde_json::json;

struct Computer {
    engine: Arc<Engine>,
    watch: PathBuf,
    out: PathBuf,
    _root: tempfile::TempDir,
}

impl Drop for Computer {
    fn drop(&mut self) {
        self.engine.stop();
    }
}

fn wait_for(what: &str, condition: impl Fn() -> bool) {
    let end = Instant::now() + Duration::from_secs(20);
    while !condition() {
        assert!(Instant::now() < end, "never: {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn computer() -> Computer {
    let root = tempfile::tempdir().unwrap();
    let watch = root.path().canonicalize().unwrap().join("in");
    fs::create_dir(&watch).unwrap();
    let engine =
        Engine::new(Paths::in_folder(root.path().join("data")), env!("CARGO_BIN_EXE_dropfold-engine").into());
    engine.update_settings(&json!({"general": {"watch_folder": watch.to_str().unwrap()}})).unwrap();
    engine.open_devices(Reach::ThisComputer).unwrap();
    engine.start();
    wait_for("running", || engine.state() == State::Running);
    Computer { engine, out: watch.join("airdrop-compress"), watch, _root: root }
}

fn pair(a: &Computer, b: &Computer) {
    let (a, b) = (a.engine.devices().unwrap(), b.engine.devices().unwrap());
    a.open_pairing();
    b.open_pairing();
    a.pair_address(&format!("127.0.0.1:{}", b.status().advert.unwrap().port)).unwrap();
    for devices in [a, b] {
        wait_for("code", || matches!(devices.status().pairing, Pairing::Asking { .. }));
        devices.answer_pairing(true);
    }
    wait_for("paired", || a.has_devices() && b.has_devices());
}

#[test]
fn results_and_settings_reach_the_other_computer() {
    let (a, b) = (computer(), computer());
    pair(&a, &b);

    fs::write(a.watch.join("note.txt"), "from a").unwrap();
    wait_for("the result on the other computer", || b.out.join("note.md").exists());
    assert_eq!(fs::read_to_string(b.out.join("note.md")).unwrap(), "from a\n");
    wait_for("listed", || b.engine.activity.recent(9).iter().any(|i| i.kind == "received" && i.name == "note.md"));
    assert_eq!(b.engine.activity.stats().today.files, 0, "only the computer that converted it counts it");
    assert!(!b.watch.join("note.txt").exists(), "originals stay where they are");
    #[cfg(target_os = "macos")]
    assert!(xattr::get(b.out.join("note.md"), "com.apple.quarantine").unwrap().is_some());

    // Another file under the same name keeps both, and nothing is sent back.
    fs::write(b.watch.join("note.txt"), "from b").unwrap();
    wait_for("the second one here", || b.out.join("note-1.md").exists());
    wait_for("the second one there", || a.out.join("note-1.md").exists());
    assert_eq!(fs::read_to_string(a.out.join("note-1.md")).unwrap(), "from b\n");
    let left = |c: &Computer| c.engine.devices().unwrap().status().devices[0].waiting;
    wait_for("nothing left to send", || left(&a) == 0 && left(&b) == 0);
    assert_eq!(fs::read_dir(&a.out).unwrap().count(), 2);
    assert_eq!(fs::read_dir(&b.out).unwrap().count(), 2);

    b.engine.update_settings(&json!({"images": {"format": "avif"}, "general": {"workers": 7}})).unwrap();
    wait_for("the format", || a.engine.settings().images.format == Format::Avif);
    let general = a.engine.settings().general;
    assert_eq!(general.workers, 2, "only conversion settings are shared");
    assert_eq!(general.watch_folder, a.watch.to_str().unwrap());
}
