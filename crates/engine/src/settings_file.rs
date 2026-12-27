//! The settings on disk, shared by the app and the command line.

use std::fs;
use std::io;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::SystemTime;

use dropfold_core::settings::{Settings, ValidationError};
use dropfold_core::storage;
use serde_json::Value;

#[derive(Debug, thiserror::Error)]
pub enum SaveError {
    #[error(transparent)]
    Invalid(#[from] ValidationError),
    #[error("The settings couldn't be saved: {0}")]
    Io(#[from] io::Error),
}

pub struct SettingsFile {
    path: PathBuf,
    state: Mutex<(Settings, Option<SystemTime>)>,
}

impl SettingsFile {
    pub fn open(path: PathBuf) -> Self {
        let state = Mutex::new(Self::read(&path));
        Self { path, state }
    }

    fn read(path: &PathBuf) -> (Settings, Option<SystemTime>) {
        let modified = fs::metadata(path).and_then(|m| m.modified()).ok();
        let text = match fs::read_to_string(path) {
            Ok(text) => text,
            Err(e) => {
                if e.kind() != io::ErrorKind::NotFound {
                    log::error!("Couldn't read {} ({e}); using defaults", path.display());
                }
                return (Settings::default(), modified);
            }
        };
        let (settings, problems) = Settings::load(&text);
        for problem in problems {
            log::warn!("Ignoring invalid setting: {problem}");
        }
        (settings, modified)
    }

    fn state(&self) -> MutexGuard<'_, (Settings, Option<SystemTime>)> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn current(&self) -> Settings {
        self.state().0.clone()
    }

    /// Applies a partial update. Returns the settings before and after.
    pub fn update(&self, patch: &Value) -> Result<(Settings, Settings), SaveError> {
        let mut state = self.state();
        let new = state.0.patched(patch)?;
        let modified = self.write(&new)?;
        let old = std::mem::replace(&mut *state, (new.clone(), modified)).0;
        Ok((old, new))
    }

    /// Saves what the user decided about one plugin; `None` forgets it.
    pub fn set_plugin(&self, id: &str, value: Option<Value>) -> Result<(), SaveError> {
        let mut state = self.state();
        let mut new = state.0.clone();
        match value {
            Some(value) => drop(new.plugins.insert(id.to_owned(), value)),
            None => drop(new.plugins.remove(id)),
        }
        let modified = self.write(&new)?;
        *state = (new, modified);
        Ok(())
    }

    fn write(&self, settings: &Settings) -> io::Result<Option<SystemTime>> {
        let text = serde_json::to_string_pretty(settings)?;
        storage::locked(&self.path, || storage::write_atomic(&self.path, text.as_bytes()))?;
        Ok(fs::metadata(&self.path).and_then(|m| m.modified()).ok())
    }

    /// Picks up changes made by another process.
    pub fn reload(&self) -> Option<(Settings, Settings)> {
        let modified = fs::metadata(&self.path).and_then(|m| m.modified()).ok()?;
        let mut state = self.state();
        if state.1 == Some(modified) {
            return None;
        }
        let new = Self::read(&self.path);
        let old = std::mem::replace(&mut *state, new.clone()).0;
        (old != new.0).then_some((old, new.0))
    }
}
