//! Where the app keeps its files.

use std::env;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use dropfold_core::settings::Settings;

#[derive(Clone, Debug)]
pub struct Paths {
    pub support: PathBuf,
    pub logs: PathBuf,
}

pub fn home() -> PathBuf {
    env::home_dir().unwrap_or_else(|| PathBuf::from("."))
}

fn variable(names: &[&str]) -> Option<PathBuf> {
    names.iter().find_map(|n| env::var_os(n).filter(|v| !v.is_empty())).map(PathBuf::from)
}

impl Paths {
    pub fn in_folder(support: PathBuf) -> Self {
        Self { logs: support.join("logs"), support }
    }

    /// `DROPFOLD_HOME` moves everything elsewhere; version 2's name for it still works.
    pub fn standard() -> Self {
        if let Some(folder) = variable(&["DROPFOLD_HOME", "AIRDROP_COMPRESS_HOME"]) {
            return Self::in_folder(folder);
        }
        if cfg!(target_os = "macos") {
            // Version 2's folder. Sharing it keeps the user's settings and history, and its lock
            // stops the two versions from converting the same files at once.
            let library = home().join("Library");
            Self {
                support: library.join("Application Support/AirDropCompress"),
                logs: library.join("Logs/AirDropCompress"),
            }
        } else if cfg!(windows) {
            Self::in_folder(variable(&["LOCALAPPDATA"]).unwrap_or_else(home).join("Dropfold"))
        } else {
            Self::in_folder(
                variable(&["XDG_DATA_HOME"]).unwrap_or_else(|| home().join(".local/share")).join("dropfold"),
            )
        }
    }

    pub fn settings(&self) -> PathBuf {
        self.support.join("settings.json")
    }

    pub fn history(&self) -> PathBuf {
        self.support.join("processed.json")
    }

    pub fn activity(&self) -> PathBuf {
        self.support.join("activity.json")
    }

    pub fn plugins(&self) -> PathBuf {
        self.support.join("plugins")
    }

    pub fn engine_lock(&self) -> PathBuf {
        self.support.join("engine.lock")
    }

    pub fn log_file(&self) -> PathBuf {
        self.logs.join("airdrop-compress.log")
    }

    /// Creates the folders, readable only by this user: they hold the names of received files.
    pub fn create(&self) -> io::Result<()> {
        for folder in [&self.support, &self.logs] {
            fs::create_dir_all(folder)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(folder, fs::Permissions::from_mode(0o700))?;
            }
        }
        Ok(())
    }
}

/// `~/x` becomes a full path.
fn expand(path: &str) -> PathBuf {
    match path.strip_prefix('~') {
        Some("") => home(),
        Some(rest) if rest.starts_with(['/', '\\']) => home().join(&rest[1..]),
        _ => PathBuf::from(path),
    }
}

pub fn watch_folder(settings: &Settings) -> PathBuf {
    if let Some(folder) = variable(&["DROPFOLD_WATCH", "AIRDROP_DIR"]) {
        return folder;
    }
    if !settings.general.watch_folder.is_empty() {
        return expand(&settings.general.watch_folder);
    }
    let sorted = home().join("Desktop/AirDrop");
    if cfg!(target_os = "macos") && sorted.is_dir() { sorted } else { home().join("Downloads") }
}

pub fn output_folder(settings: &Settings, watch: &Path) -> PathBuf {
    let name = settings.general.output_folder.as_str();
    watch.join(expand(if name.is_empty() { "airdrop-compress" } else { name }))
}
