//! Connects the engine to the person's other devices: new results go out, theirs land in the
//! results folder, and the conversion settings stay the same everywhere.

use std::fs;
use std::io;
use std::path::Path;
use std::sync::Weak;
use std::time::UNIX_EPOCH;

use dropfold_core::activity::Status;
use dropfold_core::history::fingerprint;
use dropfold_core::settings::Settings;
use dropfold_sync::{Devices, Host, Reach};
use serde_json::{Map, Value};

use crate::engine::Engine;
use crate::platform;

/// The sections that all devices share. Folders, notifications and plugins belong to one device,
/// and another one must never be able to change them.
const SHARED: [&str; 2] = ["images", "documents"];

fn shared(settings: &Settings) -> Map<String, Value> {
    let all = serde_json::to_value(settings).unwrap_or_default();
    SHARED.iter().filter_map(|s| Some(((*s).to_owned(), all.get(*s)?.clone()))).collect()
}

/// What changed in the shared sections, as a patch.
fn changes(old: &Settings, new: &Settings) -> Map<String, Value> {
    let (old, new) = (shared(old), shared(new));
    let section = |(name, values): (String, Value)| {
        let values: Map<_, _> = values
            .as_object()?
            .iter()
            .filter(|(key, value)| old.get(&name).and_then(|s| s.get(*key)) != Some(*value))
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect();
        (!values.is_empty()).then(|| (name, values.into()))
    };
    new.into_iter().filter_map(section).collect()
}

struct EngineHost(Weak<Engine>);

impl Host for EngineHost {
    fn changed(&self) {
        if let Some(engine) = self.0.upgrade() {
            engine.notify_change();
        }
    }

    fn receive(&self, file: &Path, name: &str, from: &str) -> io::Result<String> {
        let engine = self.0.upgrade().ok_or_else(|| io::Error::other("the app is closing"))?;
        let saved = engine.place_received(file, name)?;
        let id = engine.activity.start(&saved, "received");
        engine.update_item(id, |item| {
            item.status = Status::Done;
            item.after = fs::metadata(engine.output_folder().join(&saved)).map_or(0, |m| m.len());
            item.outputs = vec![saved.clone()];
            item.message = format!("From {from}");
        });
        Ok(saved)
    }

    fn still_has(&self, name: &str) -> bool {
        self.0.upgrade().is_some_and(|engine| engine.output_folder().join(name).exists())
    }

    fn settings(&self, values: &Map<String, Value>) {
        let Some(engine) = self.0.upgrade() else { return };
        let patch: Map<_, _> = values
            .iter()
            .filter(|(k, _)| SHARED.contains(&k.as_str()))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        engine.accept_settings(&patch.into());
    }

    fn finished(&self, from: &str, files: usize) {
        if let Some(engine) = self.0.upgrade() {
            let plural = if files == 1 { "" } else { "s" };
            engine.report(&format!("{files} file{plural} received from {from}"));
        }
    }
}

impl Engine {
    /// The other devices. `None` before the start, or while another copy of the app looks after them.
    pub fn devices(&self) -> Option<&Devices> {
        self.devices.get().map(AsRef::as_ref)
    }

    /// Gets the list of devices without connecting to them.
    pub fn open_devices(&self, reach: Reach) -> Option<&Devices> {
        let _one_at_a_time = crate::engine::lock(&self.opening_devices);
        if self.devices.get().is_none() {
            let host = Box::new(EngineHost(self.this.clone()));
            let opened = self
                .paths
                .create()
                .and_then(|()| Devices::open(&self.paths.sync(), &platform::computer_name(), reach, host));
            match opened {
                Ok(Some(devices)) => {
                    let settings = self.settings();
                    let modified = fs::metadata(self.paths.settings()).and_then(|m| m.modified()).ok();
                    let changed =
                        modified.and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(1, |d| d.as_millis());
                    let untouched = changes(&Settings::default(), &settings).is_empty();
                    let at = if untouched { 0 } else { u64::try_from(changed).unwrap_or(1) };
                    if let Err(e) = devices.introduce_settings(&shared(&settings), at) {
                        log::error!("Couldn't save the settings for other devices: {e}");
                    }
                    let _ = self.devices.set(devices);
                }
                Ok(None) => log::info!("Another copy of the app looks after the other devices"),
                Err(e) => log::error!("Couldn't open the list of devices: {e}"),
            }
        }
        self.devices()
    }

    pub(crate) fn share_results(&self, output: &Path, names: &[String]) {
        let Some(devices) = self.devices() else { return };
        for name in names {
            if let Err(e) = devices.share(&output.join(name), name, false) {
                log::error!("Couldn't share {name}: {e}");
            }
        }
    }

    pub(crate) fn share_settings(&self, old: &Settings, new: &Settings) {
        let changes = changes(old, new);
        if let Some(devices) = self.devices()
            && !changes.is_empty()
            && let Err(e) = devices.set_settings(&changes)
        {
            log::error!("Couldn't share the settings: {e}");
        }
    }

    /// Puts a file from another device into the results folder.
    fn place_received(&self, file: &Path, name: &str) -> io::Result<String> {
        let output = self.output_folder();
        fs::create_dir_all(&output)?;
        if self.watch_folder().canonicalize().ok() == Some(output.canonicalize()?) {
            // It would be converted, and the result sent back.
            return Err(io::Error::other("the results folder is the watched folder"));
        }
        let _one_at_a_time = crate::engine::lock(&self.placing);
        let same = output.join(name);
        if same.is_file() && fingerprint(&same)? == fingerprint(file)? {
            return Ok(name.to_owned());
        }
        // A copy, because the results may be on another disk.
        let mut copy = tempfile::Builder::new().prefix(".sync-").tempfile_in(&output)?;
        io::copy(&mut fs::File::open(file)?, &mut copy)?;
        copy.as_file().sync_all()?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            copy.as_file().set_permissions(fs::Permissions::from_mode(0o644))?;
        }
        platform::mark_received(copy.path());
        let (stem, extension) = name.rsplit_once('.').unwrap_or((name, ""));
        for n in 0..10_000 {
            let name = if n == 0 { name.to_owned() } else { format!("{stem}-{n}.{extension}") };
            match copy.persist_noclobber(output.join(&name)) {
                Ok(_) => return Ok(name),
                Err(e) if e.error.kind() == io::ErrorKind::AlreadyExists => copy = e.file,
                Err(e) => return Err(e.error),
            }
        }
        Err(io::Error::other("no free file name"))
    }

    fn accept_settings(&self, patch: &Value) {
        match self.settings.accept(patch) {
            Ok((old, new)) => self.apply(&old, &new),
            Err(e) => log::error!("Couldn't save the settings from another device: {e}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn only_conversion_settings_are_shared() {
        let old = Settings::default();
        let new = old
            .patched(&json!({"general": {"watch_folder": "/x", "workers": 4}, "images": {"webp_quality": 70}}))
            .unwrap();
        assert_eq!(Value::from(changes(&old, &new)), json!({"images": {"webp_quality": 70}}));
        assert!(changes(&new, &new).is_empty());
        assert!(shared(&new).len() == 2 && shared(&new).contains_key("documents"));
    }
}
