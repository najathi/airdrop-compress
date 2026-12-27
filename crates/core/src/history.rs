//! Duplicate protection: remembers converted files by content (`processed.json`).

use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

use crate::storage;

/// The SHA-256 of a file, in hexadecimal.
pub fn fingerprint(path: &Path) -> io::Result<String> {
    let mut file = File::open(path)?;
    let mut hash = Sha256::new();
    let mut buffer = vec![0; 1 << 18];
    loop {
        match file.read(&mut buffer)? {
            0 => break,
            n => hash.update(&buffer[..n]),
        }
    }
    Ok(hash.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

pub struct History {
    path: PathBuf,
    in_progress: Mutex<HashSet<String>>,
}

impl History {
    pub fn new(path: PathBuf) -> Self {
        Self { path, in_progress: Mutex::default() }
    }

    fn load(&self) -> io::Result<Map<String, Value>> {
        match fs::read(&self.path) {
            Ok(data) => Ok(serde_json::from_slice(&data).unwrap_or_default()),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Map::new()),
            Err(e) => Err(e),
        }
    }

    fn update(&self, change: impl FnOnce(&mut Map<String, Value>)) -> io::Result<()> {
        storage::locked(&self.path, || {
            let mut all = self.load()?;
            change(&mut all);
            storage::write_atomic(&self.path, serde_json::to_string_pretty(&all)?.as_bytes())
        })
    }

    /// Reserves a file for conversion, or says why it should be skipped.
    pub fn claim(&self, fingerprint: &str, output_folder: &Path) -> io::Result<Result<(), String>> {
        let mut in_progress = self.in_progress.lock().unwrap_or_else(PoisonError::into_inner);
        if in_progress.contains(fingerprint) {
            return Ok(Err("Already being processed".into()));
        }
        // Read each time: another process may have added records.
        if let Some(entry) = self.load()?.get(fingerprint) {
            let single = entry.get("output").and_then(Value::as_str);
            let many = entry.get("outputs").and_then(Value::as_array).into_iter().flatten();
            let existing = many.filter_map(Value::as_str).chain(single).find(|o| output_folder.join(o).exists());
            if let Some(name) = existing {
                return Ok(Err(format!("Already converted to {name}")));
            }
        }
        in_progress.insert(fingerprint.to_owned());
        Ok(Ok(()))
    }

    /// Ends a conversion. `outputs` is empty when nothing was made.
    pub fn finish(&self, fingerprint: &str, source: &str, outputs: &[String]) -> io::Result<()> {
        let result = match outputs {
            [] => Ok(()),
            [first, ..] => self.update(|all| {
                all.insert(
                    fingerprint.to_owned(),
                    json!({
                        "source": source,
                        "output": first,
                        "outputs": outputs,
                        "converted_at": jiff::ZonedDateTime::now().strftime("%Y-%m-%d %H:%M:%S").to_string(),
                    }),
                );
            }),
        };
        self.in_progress.lock().unwrap_or_else(PoisonError::into_inner).remove(fingerprint);
        result
    }

    pub fn len(&self) -> usize {
        self.load().map_or(0, |all| all.len())
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn clear(&self) -> io::Result<()> {
        self.update(Map::clear)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remembers_until_the_result_is_deleted() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.txt");
        fs::write(&file, "abc").unwrap();
        let id = fingerprint(&file).unwrap();
        assert_eq!(id, "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");

        let history = History::new(dir.path().join("processed.json"));
        assert_eq!(history.claim(&id, dir.path()).unwrap(), Ok(()));
        assert!(history.claim(&id, dir.path()).unwrap().is_err(), "in progress");
        fs::write(dir.path().join("a.md"), "x").unwrap();
        history.finish(&id, "a.txt", &["a.md".into()]).unwrap();

        let again = History::new(dir.path().join("processed.json"));
        assert_eq!(again.claim(&id, dir.path()).unwrap(), Err("Already converted to a.md".into()));
        fs::remove_file(dir.path().join("a.md")).unwrap();
        assert_eq!(again.claim(&id, dir.path()).unwrap(), Ok(()));
        assert_eq!(again.len(), 1);
    }

    #[test]
    fn reads_version_1_records() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("p.json"), r#"{"id":{"source":"a","output":"a.webp"}}"#).unwrap();
        fs::write(dir.path().join("a.webp"), "x").unwrap();
        assert!(History::new(dir.path().join("p.json")).claim("id", dir.path()).unwrap().is_err());
    }
}
