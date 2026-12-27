//! Sharing with the person's other devices, for the phone apps. They send commands as JSON and
//! get the state back as JSON; `wait` answers as soon as something changes.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use dropfold_sync::{Devices, Host, Reach};
use serde::Deserialize;
use serde_json::{Map, Value, json};

/// How long `wait` waits when nothing happens.
const PATIENCE: Duration = Duration::from_secs(25);

#[derive(Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
enum Command {
    /// First of all, once: `settings` are the phone's own, `changed` if they aren't the defaults.
    Open {
        folder: PathBuf,
        name: String,
        settings: Map<String, Value>,
        changed: bool,
    },
    Start,
    Stop,
    Wait {
        revision: u64,
    },
    OpenPairing,
    ClosePairing,
    Pair {
        id: String,
    },
    PairAddress {
        address: String,
    },
    Answer {
        same: bool,
    },
    Remove {
        key: String,
    },
    Sharing {
        files: bool,
        settings: bool,
    },
    /// Sends a copy of this file to the other devices.
    Share {
        path: PathBuf,
        name: String,
    },
    Settings {
        values: Map<String, Value>,
    },
    /// The app has saved a received file where the person can see it.
    Taken {
        id: String,
    },
    /// What the system's own discovery found, on iOS.
    Found {
        id: String,
        name: Option<String>,
        addresses: Vec<String>,
    },
    Lost {
        id: String,
    },
}

/// Received files wait in a folder of their own until the app takes them.
struct Phone {
    received: PathBuf,
    settings: Arc<Mutex<Option<Map<String, Value>>>>,
}

impl Host for Phone {
    fn changed(&self) {}

    fn receive(&self, file: &Path, name: &str, from: &str) -> io::Result<String> {
        let id = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos());
        let folder = self.received.join(id.to_string());
        fs::create_dir_all(folder.join("file"))?;
        fs::write(folder.join("from"), from)?;
        // Last, so a half-made folder is never taken for a file.
        fs::rename(file, folder.join("file").join(name))?;
        Ok(name.to_owned())
    }

    /// The app can't tell, and nobody wants a file back that they deleted.
    fn still_has(&self, _: &str) -> bool {
        true
    }

    fn settings(&self, values: &Map<String, Value>) {
        *lock(&self.settings) = Some(values.clone());
    }

    fn finished(&self, _: &str, _: usize) {}
}

struct Open {
    devices: Arc<Devices>,
    received: PathBuf,
    settings: Arc<Mutex<Option<Map<String, Value>>>>,
}

static OPEN: Mutex<Option<Arc<Open>>> = Mutex::new(None);

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Files that arrived, oldest first.
fn received(folder: &Path) -> Vec<Value> {
    let mut list: Vec<_> = fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let file = fs::read_dir(entry.path().join("file")).ok()?.flatten().next()?;
            let from = fs::read_to_string(entry.path().join("from")).unwrap_or_default();
            let (id, name) = (entry.file_name().into_string().ok()?, file.file_name().into_string().ok()?);
            Some((id.clone(), json!({"id": id, "name": name, "path": file.path(), "from": from})))
        })
        .collect();
    list.sort_by(|a, b| a.0.cmp(&b.0));
    list.into_iter().map(|(_, value)| value).collect()
}

fn open(folder: &Path, name: &str, settings: &Map<String, Value>, changed: bool) -> Result<Arc<Open>, String> {
    let mut slot = lock(&OPEN);
    if let Some(open) = &*slot {
        return Ok(open.clone());
    }
    let text = |e: io::Error| e.to_string();
    let pending = Arc::new(Mutex::new(None));
    let received = folder.join("received");
    let host = Phone { received: received.clone(), settings: pending.clone() };
    let devices = Devices::open(folder, name, Reach::Network, Box::new(host))
        .map_err(text)?
        .ok_or("Another copy of Dropfold is running")?;
    // When they were changed isn't known, so they lose against any other device's own.
    devices.introduce_settings(settings, u64::from(changed)).map_err(text)?;
    Ok(slot.insert(Arc::new(Open { devices, received, settings: pending })).clone())
}

fn run(command: Command) -> Result<Value, String> {
    let text = |e: io::Error| e.to_string();
    let current = || lock(&OPEN).clone().ok_or_else(|| "Not open yet".to_owned());
    let open = match &command {
        Command::Open { folder, name, settings, changed } => open(folder, name, settings, *changed)?,
        _ => current()?,
    };
    let devices = &open.devices;
    let mut status = None;
    match command {
        Command::Open { .. } => {}
        Command::Start => devices.start(),
        Command::Stop => devices.stop(),
        Command::Wait { revision } => {
            status = Some(devices.wait(revision, PATIENCE));
        }
        Command::OpenPairing => devices.open_pairing(),
        Command::ClosePairing => devices.close_pairing(),
        Command::Pair { id } => devices.pair(&id),
        Command::PairAddress { address } => devices.pair_address(&address)?,
        Command::Answer { same } => devices.answer_pairing(same),
        Command::Remove { key } => devices.remove(&key).map_err(text)?,
        Command::Sharing { files, settings } => devices.set_sharing(files, settings).map_err(text)?,
        Command::Share { path, name } => devices.share(&path, &name, true).map_err(text)?,
        Command::Settings { values } => devices.set_settings(&values).map_err(text)?,
        Command::Taken { id } => {
            // Only ever a folder this module made.
            if !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()) {
                fs::remove_dir_all(open.received.join(id)).map_err(text)?;
            }
        }
        Command::Found { id, name, addresses } => {
            devices.found(&id, name.as_deref(), addresses.iter().filter_map(|a| a.parse().ok()).collect());
        }
        Command::Lost { id } => devices.lost(&id),
    }
    let waited = status.is_some();
    let status = status.unwrap_or_else(|| devices.status());
    let mut answer = serde_json::to_value(status).map_err(|e| e.to_string())?;
    if waited {
        answer["received"] = received(&open.received).into();
        answer["settings"] = lock(&open.settings).take().map_or(Value::Null, Value::Object);
    }
    Ok(answer)
}

/// Runs one command. The answer is the state, or an object with only `error`.
pub fn command(text: &str) -> String {
    let parsed = serde_json::from_str(text).map_err(|e| e.to_string());
    // A bug here must not take the app down with it.
    let result = std::panic::catch_unwind(|| parsed.and_then(run)).unwrap_or_else(|_| Err("Something broke".into()));
    result.unwrap_or_else(|message| json!({"error": message})).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask(command_json: Value) -> Value {
        serde_json::from_str(&command(&command_json.to_string())).unwrap()
    }

    #[test]
    fn answers_the_apps() {
        assert_eq!(ask(json!({"do": "start"}))["error"], "Not open yet");
        assert!(ask(json!({"do": "dance"}))["error"].as_str().unwrap().contains("dance"));
        let folder = tempfile::tempdir().unwrap();
        let open = json!({"do": "open", "folder": folder.path(), "name": "Pixel", "settings": {}, "changed": false});
        let status = ask(open);
        assert_eq!((&status["name"], &status["pairing"]["is"]), (&json!("Pixel"), &json!("closed")));

        let phone = Phone { received: folder.path().join("received"), settings: Arc::default() };
        let file = folder.path().join("x.part");
        fs::write(&file, "hi").unwrap();
        phone.receive(&file, "note.md", "Mac").unwrap();
        let state = ask(json!({"do": "wait", "revision": 99}));
        let received = &state["received"][0];
        assert_eq!((&received["name"], &received["from"]), (&json!("note.md"), &json!("Mac")));
        assert_eq!(fs::read_to_string(received["path"].as_str().unwrap()).unwrap(), "hi");
        assert_eq!(state["settings"], Value::Null);
        ask(json!({"do": "taken", "id": received["id"]}));
        ask(json!({"do": "taken", "id": "../received"}));
        assert_eq!(ask(json!({"do": "wait", "revision": 99}))["received"], json!([]));
        assert!(folder.path().join("received").exists());
    }
}
