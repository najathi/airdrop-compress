//! What is remembered between starts: this device's key, the paired devices and what still has
//! to be sent (`sync.json`).

use std::collections::VecDeque;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use dropfold_core::storage;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// How many results are remembered, so one isn't sent to a device that has it.
const KEEP_KNOWN: usize = 5000;
/// A device that hasn't been seen for this long misses the oldest results.
const KEEP_WAITING: f64 = 30.0 * 24.0 * 3600.0;
const MOST_WAITING: usize = 2000;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Peer {
    /// Its public key, in hexadecimal.
    pub key: String,
    pub name: String,
    /// Where it was last reached.
    pub address: String,
    pub synced: Option<f64>,
}

/// A result that some devices don't have yet.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Waiting {
    pub id: u64,
    /// Relative paths are in the outbox and deleted once every device has the file.
    pub path: PathBuf,
    pub name: String,
    pub added: f64,
    pub to: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Known {
    pub sha256: String,
    pub name: String,
}

/// Conversion settings and when they were last changed, in milliseconds. The newest win.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Shared {
    pub at: u64,
    pub values: Map<String, Value>,
}

impl Shared {
    /// Every device must pick the same winner, also when two were changed at the same time.
    pub fn is_newer_than(&self, other: &Self) -> bool {
        (self.at, text(&self.values)) > (other.at, text(&other.values))
    }
}

/// The same text for the same values, in whatever order they are kept.
fn text(values: &Map<String, Value>) -> String {
    let mut parts: Vec<_> = values
        .iter()
        .map(|(key, value)| match value {
            Value::Object(inner) => format!("{key}:{{{}}}", text(inner)),
            other => format!("{key}:{other}"),
        })
        .collect();
    parts.sort_unstable();
    parts.join(",")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_tie_has_the_same_winner_everywhere() {
        let shared = |at, text: &str| Shared { at, values: serde_json::from_str(text).unwrap_or_default() };
        let (one, same) = (shared(1, r#"{"a":{"x":1,"y":2},"b":3}"#), shared(1, r#"{"b":3,"a":{"y":2,"x":1}}"#));
        assert!(!one.is_newer_than(&same) && !same.is_newer_than(&one));
        let other = Shared { at: 1, values: json!({"a": 1}).as_object().cloned().unwrap_or_default() };
        assert_ne!(one.is_newer_than(&other), other.is_newer_than(&one));
        assert!(shared(2, "{}").is_newer_than(&one));
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Data {
    /// This device's private key, in hexadecimal.
    pub key: String,
    pub peers: Vec<Peer>,
    pub outbox: Vec<Waiting>,
    pub known: VecDeque<Known>,
    pub settings: Shared,
    pub share_files: bool,
    pub share_settings: bool,
}

impl Default for Data {
    fn default() -> Self {
        Self {
            key: String::new(),
            peers: Vec::new(),
            outbox: Vec::new(),
            known: VecDeque::new(),
            settings: Shared::default(),
            share_files: true,
            share_settings: true,
        }
    }
}

impl Data {
    pub fn peer(&self, key: &str) -> Option<&Peer> {
        self.peers.iter().find(|p| p.key == key)
    }

    pub fn waiting_for(&self, key: &str) -> usize {
        self.outbox.iter().filter(|w| w.to.iter().any(|k| k == key)).count()
    }

    pub fn remember(&mut self, sha256: String, name: String) {
        self.known.retain(|k| k.sha256 != sha256);
        self.known.push_back(Known { sha256, name });
        while self.known.len() > KEEP_KNOWN {
            self.known.pop_front();
        }
    }
}

pub fn now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64())
}

pub struct Store {
    folder: PathBuf,
    data: Mutex<Data>,
}

impl Store {
    pub fn open(folder: &Path) -> io::Result<Self> {
        let data = match fs::read(folder.join("sync.json")) {
            Ok(text) => serde_json::from_slice(&text).unwrap_or_else(|e| {
                log::error!("The list of devices is damaged ({e}); they have to be paired again");
                Data::default()
            }),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Data::default(),
            Err(e) => return Err(e),
        };
        Ok(Self { folder: folder.to_owned(), data: Mutex::new(data) })
    }

    pub fn outbox(&self) -> PathBuf {
        self.folder.join("outbox")
    }

    pub fn file(&self, waiting: &Waiting) -> PathBuf {
        // An absolute path replaces the folder in front of it.
        self.outbox().join(&waiting.path)
    }

    pub fn data(&self) -> MutexGuard<'_, Data> {
        self.data.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Changes the data and saves it.
    pub fn update<T>(&self, change: impl FnOnce(&mut Data) -> T) -> io::Result<T> {
        let mut data = self.data();
        let before: Vec<_> = data.outbox.iter().map(|w| w.path.clone()).collect();
        let result = change(&mut data);
        let limit = now() - KEEP_WAITING;
        let too_many = data.outbox.len().saturating_sub(MOST_WAITING);
        data.outbox.drain(..too_many);
        data.outbox.retain(|w| !w.to.is_empty() && w.added > limit);
        for path in before.iter().filter(|p| p.is_relative() && !data.outbox.iter().any(|w| w.path == **p)) {
            // Its own folder holds nothing else.
            if let Some(folder) = path.parent().filter(|f| !f.as_os_str().is_empty()) {
                let _ = fs::remove_dir_all(self.outbox().join(folder));
            }
        }
        let path = self.folder.join("sync.json");
        storage::write_atomic(&path, &serde_json::to_vec_pretty(&*data)?)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            // It holds the private key.
            fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
        }
        Ok(result)
    }
}
