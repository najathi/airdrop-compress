//! Recent activity and daily statistics (`activity.json`).

use std::collections::{BTreeMap, VecDeque};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::storage;

const KEEP_ITEMS: usize = 200;
const SAVE_ITEMS: usize = 100;
const KEEP_DAYS: usize = 90;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    #[default]
    Queued,
    Processing,
    Done,
    Skipped,
    Failed,
}

impl Status {
    pub fn is_final(self) -> bool {
        matches!(self, Self::Done | Self::Skipped | Self::Failed)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Item {
    pub id: u64,
    pub name: String,
    /// `image`, `document`, `plugin`, `received` (from another device) or `other`.
    pub kind: String,
    pub status: Status,
    pub message: String,
    pub before: u64,
    pub after: u64,
    pub outputs: Vec<String>,
    pub processor: String,
    pub started: f64,
    pub finished: Option<f64>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Day {
    pub files: u64,
    pub failed: u64,
    pub before: u64,
    pub after: u64,
}

impl Day {
    pub fn saved(&self) -> u64 {
        self.before.saturating_sub(self.after)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Stats {
    pub today: Day,
    pub total: Day,
    pub busy: usize,
}

#[derive(Default)]
struct State {
    /// Newest first.
    items: VecDeque<Item>,
    days: BTreeMap<String, Day>,
    revision: u64,
    last_id: u64,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    items: Vec<serde_json::Value>,
    days: BTreeMap<String, Day>,
}

pub struct Activity {
    path: PathBuf,
    state: Mutex<State>,
    /// Held while saving, so an older state never replaces a newer one. The date of the last save
    /// tells whether another process has written the file since.
    saved: Mutex<Option<SystemTime>>,
}

fn now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64())
}

/// The local date and time, for logs.
pub fn timestamp() -> String {
    jiff::ZonedDateTime::now().strftime("%Y-%m-%d %H:%M:%S").to_string()
}

fn today() -> String {
    jiff::ZonedDateTime::now().strftime("%Y-%m-%d").to_string()
}

impl Activity {
    pub fn load(path: PathBuf) -> Self {
        let saved = Mutex::new(Self::modified(&path));
        Self { state: Mutex::new(Self::read(&path)), saved, path }
    }

    fn modified(path: &Path) -> Option<SystemTime> {
        std::fs::metadata(path).and_then(|m| m.modified()).ok()
    }

    /// Takes over what another process saved. Only for when nothing is being converted.
    pub fn reload(&self) {
        let mut saved = self.saved.lock().unwrap_or_else(PoisonError::into_inner);
        let modified = Self::modified(&self.path);
        if modified.is_none() || modified == *saved {
            return;
        }
        *saved = modified;
        let mut state = self.state();
        let revision = state.revision + 1;
        *state = State { revision, ..Self::read(&self.path) };
    }

    fn save(&self) -> io::Result<()> {
        let mut saved = self.saved.lock().unwrap_or_else(PoisonError::into_inner);
        let data = Self::to_json(&self.state())?;
        storage::write_atomic(&self.path, &data)?;
        *saved = Self::modified(&self.path);
        Ok(())
    }

    fn read(path: &Path) -> State {
        let saved: Saved =
            std::fs::read(path).ok().and_then(|data| serde_json::from_slice(&data).ok()).unwrap_or_default();
        let mut state = State { days: saved.days, ..State::default() };
        // One unreadable entry doesn't cost the others.
        let items = saved.items.into_iter().filter_map(|v| serde_json::from_value::<Item>(v).ok());
        for mut item in items.filter(|i| i.status.is_final()).collect::<Vec<_>>().into_iter().rev() {
            state.last_id += 1;
            item.id = state.last_id;
            state.items.push_front(item);
        }
        state
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Adds a queued file and returns its id.
    pub fn start(&self, name: &str, kind: &str) -> u64 {
        let mut state = self.state();
        state.last_id += 1;
        state.revision += 1;
        let id = state.last_id;
        let item = Item { id, name: name.into(), kind: kind.into(), started: now(), ..Item::default() };
        state.items.push_front(item);
        state.items.truncate(KEEP_ITEMS);
        id
    }

    /// Removes an entry that will be started again later.
    pub fn forget(&self, id: u64) {
        let mut state = self.state();
        state.items.retain(|i| i.id != id);
        state.revision += 1;
    }

    pub fn update(&self, id: u64, change: impl FnOnce(&mut Item)) -> io::Result<()> {
        {
            let mut state = self.state();
            state.revision += 1;
            let Some(item) = state.items.iter_mut().find(|i| i.id == id) else { return Ok(()) };
            change(item);
            if !item.status.is_final() || item.finished.is_some() {
                return Ok(());
            }
            item.finished = Some(now());
            let item = item.clone();
            // What another device converted counts there.
            if item.status != Status::Skipped && item.kind != "received" {
                let day = state.days.entry(today()).or_default();
                if item.status == Status::Failed {
                    day.failed += 1;
                } else {
                    day.files += 1;
                    if item.kind == "image" {
                        day.before += item.before;
                        day.after += item.after;
                    }
                }
            }
            while state.days.len() > KEEP_DAYS {
                state.days.pop_first();
            }
        }
        self.save()
    }

    fn to_json(state: &State) -> io::Result<Vec<u8>> {
        let finished = state.items.iter().filter(|i| i.finished.is_some()).take(SAVE_ITEMS);
        let items = finished.map(serde_json::to_value).collect::<Result<_, _>>()?;
        Ok(serde_json::to_vec(&Saved { items, days: state.days.clone() })?)
    }

    /// Changes whenever anything shown changes, so views only redraw when needed.
    pub fn revision(&self) -> u64 {
        self.state().revision
    }

    pub fn recent(&self, limit: usize) -> Vec<Item> {
        self.state().items.iter().take(limit).cloned().collect()
    }

    pub fn stats(&self) -> Stats {
        let state = self.state();
        let total = state.days.values().fold(Day::default(), |t, d| Day {
            files: t.files + d.files,
            failed: t.failed + d.failed,
            before: t.before + d.before,
            after: t.after + d.after,
        });
        Stats {
            today: state.days.get(&today()).copied().unwrap_or_default(),
            total,
            busy: state.items.iter().filter(|i| !i.status.is_final()).count(),
        }
    }

    pub fn clear(&self) -> io::Result<()> {
        {
            let mut state = self.state();
            state.items.clear();
            state.days.clear();
            state.revision += 1;
        }
        self.save()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_and_survives_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("activity.json");
        let log = Activity::load(path.clone());
        let photo = log.start("a.heic", "image");
        let bad = log.start("b.pdf", "document");
        log.start("c.png", "image");
        assert_eq!(log.stats().busy, 3);
        log.update(photo, |i| (i.status, i.before, i.after) = (Status::Done, 1000, 200)).unwrap();
        log.update(bad, |i| i.status = Status::Failed).unwrap();
        assert_eq!(log.stats().today, Day { files: 1, failed: 1, before: 1000, after: 200 });

        let again = Activity::load(path);
        let names: Vec<_> = again.recent(9).into_iter().map(|i| i.name).collect();
        assert_eq!(names, ["b.pdf", "a.heic"], "unfinished files are forgotten");
        assert_eq!(again.stats().total.saved(), 800);
    }

    #[test]
    fn reads_a_version_2_log() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("activity.json");
        let old = r#"{"items":[{"id":7,"name":"a.jpg","kind":"image","status":"done","message":"","before":9,
            "after":3,"outputs":["a.webp"],"processor":"Image converter","started":1.5,"finished":2.5},
            {"status":"mystery"}],"days":{"2026-10-19":{"files":4,"failed":0,"before":90,"after":30}}}"#;
        std::fs::write(&path, old).unwrap();
        let log = Activity::load(path);
        assert_eq!(log.recent(9).len(), 1);
        assert_eq!(log.stats().total.files, 4);
    }
}
