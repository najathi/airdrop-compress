use std::collections::HashMap;
use std::fs;
use std::io;
use std::net::TcpStream;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use dropfold_sync::{Devices, Host, Pairing, Presence, Reach, Status};
use serde_json::{Map, Value, json};

/// Keeps what a device receives in memory.
#[derive(Default)]
struct Inbox {
    files: Mutex<HashMap<String, Vec<u8>>>,
    settings: Mutex<Option<Value>>,
    batches: Mutex<Vec<(String, usize)>>,
    full: Mutex<bool>,
}

struct TestHost(Arc<Inbox>);

impl Host for TestHost {
    fn changed(&self) {}
    fn receive(&self, file: &Path, name: &str, _: &str) -> io::Result<String> {
        if *self.0.full.lock().unwrap() {
            return Err(io::ErrorKind::StorageFull.into());
        }
        self.0.files.lock().unwrap().insert(name.into(), fs::read(file)?);
        Ok(name.into())
    }
    fn still_has(&self, name: &str) -> bool {
        self.0.files.lock().unwrap().contains_key(name)
    }
    fn settings(&self, values: &Map<String, Value>) {
        *self.0.settings.lock().unwrap() = Some(values.clone().into());
    }
    fn finished(&self, from: &str, files: usize) {
        self.0.batches.lock().unwrap().push((from.into(), files));
    }
}

struct Phone {
    devices: Arc<Devices>,
    inbox: Arc<Inbox>,
    folder: tempfile::TempDir,
}

fn open(folder: &Path, name: &str) -> (Arc<Devices>, Arc<Inbox>) {
    let inbox = Arc::new(Inbox::default());
    let devices = Devices::open(folder, name, Reach::ThisComputer, Box::new(TestHost(inbox.clone())))
        .unwrap()
        .expect("not in use");
    devices.start();
    (devices, inbox)
}

fn phone(name: &str) -> Phone {
    let folder = tempfile::tempdir().unwrap();
    let (devices, inbox) = open(folder.path(), name);
    Phone { devices, inbox, folder }
}

impl Phone {
    fn until(&self, what: &str, condition: impl Fn(&Status) -> bool) -> Status {
        let end = Instant::now() + Duration::from_secs(15);
        loop {
            let status = self.devices.status();
            if condition(&status) {
                return status;
            }
            assert!(Instant::now() < end, "never {what}: {status:?}");
            self.devices.wait(status.revision, Duration::from_millis(100));
        }
    }

    fn address(&self) -> String {
        format!("127.0.0.1:{}", self.devices.status().advert.expect("on the network").port)
    }

    fn code(&self) -> String {
        let asking = |s: &Status| matches!(s.pairing, Pairing::Asking { .. });
        match self.until("asked", asking).pairing {
            Pairing::Asking { code, .. } => code,
            _ => unreachable!(),
        }
    }

    fn share(&self, name: &str, data: &[u8]) {
        let path = self.folder.path().join(name);
        fs::write(&path, data).unwrap();
        self.inbox.files.lock().unwrap().insert(name.into(), data.to_vec());
        self.devices.share(&path, name, true).unwrap();
        fs::remove_file(path).unwrap(); // the copy is what counts
    }

    fn has(&self, name: &str, data: &[u8]) {
        self.until(name, |_| self.inbox.files.lock().unwrap().get(name).is_some_and(|d| d == data));
    }

    fn idle(&self) {
        self.until("idle", |s| {
            s.devices.iter().all(|d| d.presence == Presence::Nearby && d.waiting == 0 && d.synced.is_some())
        });
    }
}

fn pair(a: &Phone, b: &Phone) {
    a.devices.open_pairing();
    b.devices.open_pairing();
    a.devices.pair_address(&b.address()).unwrap();
    let (code_a, code_b) = (a.code(), b.code());
    assert_eq!(code_a, code_b);
    assert_eq!(code_a.len(), 7);
    a.devices.answer_pairing(true);
    b.devices.answer_pairing(true);
    a.until("paired", |s| !s.devices.is_empty() && s.pairing == Pairing::Closed);
    b.until("paired", |s| !s.devices.is_empty() && s.pairing == Pairing::Closed);
}

fn settings(value: Value) -> Map<String, Value> {
    value.as_object().unwrap().clone()
}

#[test]
fn paired_devices_get_each_others_results_once() {
    let (a, b) = (phone("Mac"), phone("Pixel"));
    assert!(a.devices.status().advert.is_none(), "nothing listens before the first pairing");
    a.share("before.webp", b"nobody to send this to");
    pair(&a, &b);
    assert_eq!(a.devices.status().devices[0].name, "Pixel");
    assert_eq!(b.devices.status().devices[0].name, "Mac");

    let large: Vec<u8> = (0..3_000_000u32).map(|i| (i % 251) as u8).collect();
    a.share("photo.webp", &large);
    a.share("empty.md", b"");
    b.share("note.md", b"# hello");
    b.has("photo.webp", &large);
    b.has("empty.md", b"");
    a.has("note.md", b"# hello");
    a.idle();
    b.idle();
    assert!(fs::read_dir(a.folder.path().join("outbox")).unwrap().next().is_none(), "copies are deleted");
    assert!(fs::read_dir(b.folder.path().join("incoming")).unwrap().next().is_none());

    // The same result made on the other device isn't sent back.
    b.share("photo-again.webp", &large);
    b.idle();
    assert!(!a.inbox.files.lock().unwrap().contains_key("photo-again.webp"));
    // Files that could run code are neither sent nor kept.
    a.share("tool.command", b"rm");
    assert_eq!(a.devices.status().devices[0].waiting, 0);
    assert!(!b.inbox.files.lock().unwrap().contains_key("tool.command"));
    let files: usize = b.inbox.batches.lock().unwrap().iter().map(|(_, n)| n).sum();
    assert_eq!(files, 2);
}

#[test]
fn files_wait_for_a_device_that_is_away() {
    let (a, b) = (phone("Mac"), phone("Pixel"));
    pair(&a, &b);
    a.idle();
    b.idle();
    b.devices.stop();
    a.share("later.webp", b"later");
    assert_eq!(a.until("waiting", |s| s.devices[0].presence == Presence::Away).devices[0].waiting, 1);

    // Both restart, as after a night.
    a.devices.stop();
    let Phone { devices, folder, .. } = a;
    drop(devices);
    let (devices, inbox) = reopen(folder.path(), "Mac");
    let a = Phone { devices, inbox, folder };
    assert_eq!(a.devices.status().devices[0].waiting, 1);
    b.devices.start();
    // As discovery reports it.
    let advert = b.devices.status().advert.unwrap();
    a.devices.found(&advert.id, None, vec![b.address().parse().unwrap()]);
    b.has("later.webp", b"later");
    a.idle();
}

/// Threads of the previous copy may hold on to the folder for a moment.
fn reopen(folder: &Path, name: &str) -> (Arc<Devices>, Arc<Inbox>) {
    let end = Instant::now() + Duration::from_secs(10);
    loop {
        let inbox = Arc::new(Inbox::default());
        if let Some(devices) =
            Devices::open(folder, name, Reach::ThisComputer, Box::new(TestHost(inbox.clone()))).unwrap()
        {
            devices.start();
            return (devices, inbox);
        }
        assert!(Instant::now() < end, "the folder stays locked");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn a_file_that_cannot_be_saved_is_kept_for_later() {
    let (a, b) = (phone("Mac"), phone("Pixel"));
    pair(&a, &b);
    *b.inbox.full.lock().unwrap() = true;
    a.share("big.webp", b"big");
    a.until("tried", |s| s.devices[0].presence == Presence::Nearby && s.devices[0].synced.is_some());
    assert_eq!(a.devices.status().devices[0].waiting, 1);
    *b.inbox.full.lock().unwrap() = false;
    a.share("next.webp", b"next"); // any news is a reason to try again
    b.has("big.webp", b"big");
    a.idle();
}

#[test]
fn the_newest_settings_win_everywhere() {
    let (a, b) = (phone("Mac"), phone("Pixel"));
    // The desktop knows more settings than the phone, which was never changed.
    a.devices
        .introduce_settings(
            &settings(json!({"images": {"format": "avif", "effort": "best"}, "documents": {"x": 1}})),
            5,
        )
        .unwrap();
    b.devices.introduce_settings(&settings(json!({"images": {"format": "webp"}})), 0).unwrap();
    pair(&a, &b);
    let took = |phone: &Phone, wanted: Value| {
        phone.until("settings", |_| phone.inbox.settings.lock().unwrap().as_ref() == Some(&wanted));
    };
    took(&b, json!({"images": {"format": "avif", "effort": "best"}, "documents": {"x": 1}}));
    assert!(a.inbox.settings.lock().unwrap().is_none(), "nothing changed there");

    b.devices.set_settings(&settings(json!({"images": {"format": "jpeg"}}))).unwrap();
    took(&a, json!({"images": {"format": "jpeg", "effort": "best"}, "documents": {"x": 1}}));

    a.idle();
    b.idle();
    a.devices.set_sharing(true, false).unwrap();
    b.devices.set_settings(&settings(json!({"images": {"format": "auto"}}))).unwrap();
    b.share("after.md", b"x");
    a.has("after.md", b"x");
    let now = a.inbox.settings.lock().unwrap().clone().unwrap();
    assert_eq!(now["images"]["format"], "jpeg", "sharing settings is off");
}

#[test]
fn nobody_gets_in_without_both_people_agreeing() {
    let (a, b) = (phone("Mac"), phone("Stranger"));
    a.devices.open_pairing();
    let address = a.address();
    b.devices.pair_address(&address).unwrap();
    b.code();
    b.devices.answer_pairing(true);
    a.code();
    a.devices.answer_pairing(false);
    b.until("refused", |s| s.notice.as_deref() == Some("Mac didn't confirm the code"));
    a.until("closed", |s| s.notice.is_some());
    assert!(a.devices.status().devices.is_empty() && b.devices.status().devices.is_empty());

    // Not while pairing is closed, and then not even the port is open.
    a.devices.close_pairing();
    assert!(TcpStream::connect(&address).is_err());
    b.devices.pair_address(&address).unwrap();
    b.until("refused", |s| s.notice.as_deref().is_some_and(|n| n.starts_with("Couldn't reach")));

    // With a paired device it listens, but still only to that one.
    let c = phone("Tablet");
    pair(&a, &c);
    b.devices.pair_address(&a.address()).unwrap();
    b.until("refused", |s| s.notice.as_deref().is_some_and(|n| n.starts_with("Choose “Add a device”")));
    assert!(b.devices.pair_address("not an address").is_err());
    // Pairing with itself leads nowhere.
    let own = b.address();
    b.devices.pair_address(&own).unwrap();
    b.until("refused", |s| s.notice.as_deref() == Some("That is this device"));
}

#[test]
fn both_may_choose_each_other_at_once() {
    let (a, b) = (phone("Mac"), phone("Pixel"));
    a.devices.open_pairing();
    b.devices.open_pairing();
    let (to_a, to_b) = (a.address(), b.address());
    a.devices.pair_address(&to_b).unwrap();
    b.devices.pair_address(&to_a).unwrap();
    assert_eq!(a.code(), b.code());
    a.devices.answer_pairing(true);
    b.devices.answer_pairing(true);
    a.until("paired", |s| s.devices.len() == 1);
    b.until("paired", |s| s.devices.len() == 1);
}

#[test]
fn a_removed_device_is_turned_away() {
    let (a, b) = (phone("Mac"), phone("Pixel"));
    pair(&a, &b);
    let c = phone("Tablet");
    pair(&a, &c); // keeps the Mac listening
    a.idle();
    b.idle();
    let key = a.devices.status().devices.iter().find(|d| d.name == "Pixel").unwrap().key.clone();
    a.devices.remove(&key).unwrap();
    b.share("private.md", b"x");
    b.until("turned away", |s| s.devices[0].problem.as_deref().is_some_and(|p| p.starts_with("It was removed")));
    assert_eq!(b.devices.status().devices[0].waiting, 1);
    assert!(a.inbox.files.lock().unwrap().is_empty());
}

#[test]
fn garbage_on_the_port_is_harmless() {
    use std::io::{Read, Write};
    let (a, b) = (phone("Mac"), phone("Pixel"));
    pair(&a, &b);
    for garbage in [&b"GET / HTTP/1.1\r\n\r\n"[..], &[0xff; 70_000], &[0, 0, 0, 0]] {
        let mut stream = TcpStream::connect(a.address()).unwrap();
        stream.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        let _ = stream.write_all(garbage);
        let _ = stream.read(&mut [0; 100]);
    }
    b.share("fine.md", b"fine");
    a.has("fine.md", b"fine");
}
