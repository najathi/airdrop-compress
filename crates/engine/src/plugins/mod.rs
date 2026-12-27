//! Finds, checks, approves and runs plugins.
//!
//! A plugin is a folder with a `plugin.json` and a Python file, exactly as in version 2.
//!
//! * Plugins are off until the user turns them on and approves what they ask for. The approval
//!   covers a hash of the plugin's files, so any change switches it off again.
//! * Each call runs in its own sandboxed process. It can read the received file, the plugin's
//!   folder and Python, and write to a private folder. The network and other programs are
//!   blocked unless approved.
//! * Results are checked before they are moved into the output folder.
//! * Without a sandbox (today: outside macOS) plugins don't run at all.

mod manifest;

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fs;
use std::io::{self, Read};
use std::path::{Component, Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::Duration;

use dropfold_core::settings::Settings;
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

pub use manifest::{Kind as SettingKind, Manifest, Setting};

use crate::sandbox;
use crate::worker::{self, Conversion, ConvertError, Made};

const API: &str = include_str!("api.py");
const HOST: &str = include_str!("host.py");
const MAX_OUTPUTS: usize = 20;
const MAX_BYTES: u64 = 50 << 20;

/// What a plugin may ask for. Everything else is always denied.
pub const PERMISSIONS: [(&str, &str); 2] =
    [("network", "Connect to the internet"), ("subprocess", "Run other programs on this computer")];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    On,
    Off,
    NeedsApproval,
    /// Its files changed after they were approved.
    Changed,
    /// Can't run here; says why.
    Unusable(String),
}

#[derive(Debug)]
pub struct Plugin {
    pub folder: PathBuf,
    /// The manifest, or what is wrong with it.
    pub manifest: Result<Manifest, String>,
    digest: String,
}

#[derive(Debug, thiserror::Error)]
pub enum InstallError {
    #[error("A plugin with the id '{0}' is already installed")]
    Exists(String),
    #[error("{0}")]
    Invalid(String),
    #[error(transparent)]
    Io(#[from] io::Error),
}

pub struct Plugins {
    dir: PathBuf,
    found: Mutex<Vec<Arc<Plugin>>>,
}

impl Plugin {
    fn load(folder: &Path) -> Self {
        let digest = digest(folder);
        let manifest = match &digest {
            Ok(_) => Manifest::read(folder),
            Err(e) => Err(e.clone()),
        };
        Self { folder: folder.to_owned(), manifest, digest: digest.unwrap_or_default() }
    }

    pub fn status(&self, settings: &Settings) -> Status {
        let manifest = match &self.manifest {
            Ok(manifest) => manifest,
            Err(problem) => return Status::Unusable(problem.clone()),
        };
        if let Some(reason) = manifest.incompatible() {
            return Status::Unusable(reason);
        }
        if !sandbox::available() {
            return Status::Unusable("Plugins need the macOS sandbox".into());
        }
        let state = settings.plugins.get(&manifest.id).unwrap_or(&Value::Null);
        if state["enabled"] != true {
            return Status::Off;
        }
        let approved = &state["approved"];
        if approved["digest"] != *self.digest {
            return if approved["digest"].is_string() { Status::Changed } else { Status::NeedsApproval };
        }
        let granted = approved["permissions"].as_array().map_or(&[][..], Vec::as_slice);
        if manifest.permissions.iter().all(|p| granted.iter().any(|g| g == p.as_str())) {
            Status::On
        } else {
            Status::NeedsApproval
        }
    }

    /// The state to save when the user approves the plugin as it is now.
    pub fn approval(&self, settings: &Settings) -> Result<Value, String> {
        let manifest = self.manifest.as_ref().map_err(Clone::clone)?;
        if let Some(reason) = manifest.incompatible() {
            return Err(reason);
        }
        let mut state = settings.plugins.get(&manifest.id).cloned().unwrap_or_else(|| json!({}));
        state["enabled"] = true.into();
        state["approved"] = json!({
            "digest": self.digest,
            "permissions": manifest.permissions,
            "version": manifest.version,
            "at": dropfold_core::activity::timestamp(),
        });
        Ok(state)
    }

    /// The plugin's settings: saved values where they are valid, defaults elsewhere.
    pub fn values(&self, settings: &Settings) -> Map<String, Value> {
        let Ok(manifest) = &self.manifest else { return Map::new() };
        let saved = settings.plugins.get(&manifest.id).map_or(&Value::Null, |s| &s["settings"]);
        let value = |s: &Setting| saved.get(&s.key).filter(|v| s.accepts(v)).or(s.default.as_ref()).cloned();
        manifest.settings.iter().map(|s| (s.key.clone(), value(s).unwrap_or(Value::Null))).collect()
    }

    /// Runs the plugin on one file.
    pub fn run(&self, source: &Path, scratch: &Path, settings: &Settings) -> Result<Conversion, ConvertError> {
        let failed = |message: String| ConvertError::Failed(message);
        let manifest = self.manifest.as_ref().map_err(|e| failed(e.clone()))?;
        let name = &manifest.name;
        if self.status(settings) != Status::On {
            return Err(failed(format!("{name} isn't approved")));
        }
        // The approval covers exactly these files.
        if digest(&self.folder).as_ref() != Ok(&self.digest) {
            return Err(failed(format!("{name} changed on disk. Approve it again under Plugins")));
        }
        let python = python().ok_or_else(|| {
            failed(
                "Plugins need Python 3.9 or newer. Install it from python.org or with “xcode-select --install”"
                    .into(),
            )
        })?;

        let (out, host) = (scratch.join("plugin-out"), scratch.join("plugin-host"));
        let package = host.join("airdrop_compress/plugins");
        for folder in [&out, &package] {
            fs::create_dir_all(folder)?;
        }
        fs::write(host.join("airdrop_compress/__init__.py"), "")?;
        fs::write(package.join("__init__.py"), "")?;
        fs::write(package.join("api.py"), API)?;
        fs::write(host.join("host.py"), HOST)?;

        let mark = format!("@@{}@@", scratch.file_name().unwrap_or_default().to_string_lossy());
        let request = json!({
            "id": manifest.id,
            "plugin_dir": self.folder.canonicalize()?,
            "entry": manifest.entry,
            "input": source.canonicalize()?,
            "output_dir": out,
            "settings": self.values(settings),
            "mark": mark,
        });
        let allowed = |p: &str| manifest.permissions.iter().any(|m| m == p);
        let mut command =
            sandbox::plugin(python, source, &self.folder, scratch, allowed("network"), allowed("subprocess"));
        // Compiled files beside the plugin aren't part of what the user approved: look elsewhere.
        let cache = format!("pycache_prefix={}", scratch.join("pycache").display());
        command.args(["-s", "-B", "-X", &cache]).arg(host.join("host.py")).current_dir(scratch).env_clear();
        command.env("PATH", "/usr/bin:/bin:/usr/sbin:/sbin").env("LANG", "en_US.UTF-8");
        command.env("HOME", scratch).env("TMPDIR", scratch);
        let log = scratch.join("plugin.log");
        let printed = worker::run(
            command,
            &serde_json::to_vec(&request).map_err(io::Error::from)?,
            Duration::from_secs(manifest.timeout),
            fs::File::create(&log)?.into(),
        )?;
        self.log(&log);
        let Some(printed) = printed else {
            return Err(failed(format!("{name} took longer than {} seconds and was stopped", manifest.timeout)));
        };
        let printed = String::from_utf8_lossy(&printed);
        let answer: Value = printed
            .lines()
            .find_map(|line| line.strip_prefix(&mark))
            .and_then(|line| serde_json::from_str(line).ok())
            .ok_or_else(|| failed(format!("{name} stopped unexpectedly")))?;
        if let Some(reason) = answer["skip"].as_str() {
            return Err(ConvertError::Skip(format!("{name}: {reason}")));
        }
        if let Some(error) = answer["error"].as_str() {
            log::error!("[plugin {}] {}", manifest.id, answer["trace"].as_str().unwrap_or(error));
            return Err(failed(format!("{name}: {error}")));
        }
        let made = check_outputs(manifest, &out, &answer["outputs"])?;
        Ok(Conversion { made, note: name.clone() })
    }

    /// Copies the end of what the plugin printed to the app's log.
    fn log(&self, file: &Path) {
        let mut text = Vec::new();
        let read = fs::File::open(file).and_then(|f| f.take(64 << 10).read_to_end(&mut text));
        if read.is_ok() {
            for line in String::from_utf8_lossy(&text).lines().take(50) {
                log::info!("[plugin {}] {line}", self.folder.file_name().unwrap_or_default().display());
            }
        }
    }
}

/// `.svg` or `-small.png`: up to 40 plain characters, a dot, and an extension.
fn suffix_extension(suffix: &str) -> Option<String> {
    let (stem, extension) = suffix.rsplit_once('.')?;
    let stem_ok = stem.len() <= 40 && stem.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
    let extension_ok = (1..=10).contains(&extension.len()) && extension.bytes().all(|b| b.is_ascii_alphanumeric());
    (stem_ok && extension_ok).then(|| format!(".{}", extension.to_lowercase()))
}

fn check_outputs(manifest: &Manifest, folder: &Path, outputs: &Value) -> Result<Vec<Made>, ConvertError> {
    let name = &manifest.name;
    let failed = |what: String| ConvertError::Failed(format!("{name} {what}"));
    let outputs = outputs.as_array().filter(|o| o.len() <= MAX_OUTPUTS);
    let mut made = Vec::new();
    for output in outputs.ok_or_else(|| failed("returned an invalid list of files".into()))? {
        let (file, suffix) = (output["file"].as_str().unwrap_or(""), output["suffix"].as_str().unwrap_or(""));
        let plain = Path::new(file).components().eq([Component::Normal(file.as_ref())]);
        let extension = suffix_extension(suffix).filter(|_| plain);
        let extension = extension.ok_or_else(|| failed("returned an invalid file name".into()))?;
        if !manifest.outputs.contains(&extension) {
            return Err(failed(format!("made a {extension} file, which its manifest doesn't declare")));
        }
        let path = folder.join(file);
        match fs::symlink_metadata(&path) {
            Ok(meta) if meta.is_file() => made.push(Made { path, suffix: suffix.to_owned() }),
            Ok(_) => return Err(failed("returned something that isn't a regular file".into())),
            Err(_) => {} // reserved but never written
        }
    }
    if made.is_empty() { Err(ConvertError::Skip(format!("{name} made no files"))) } else { Ok(made) }
}

/// Not part of a plugin, so never installed, approved or run.
fn is_ignored(name: &OsStr) -> bool {
    ["__pycache__", ".DS_Store", ".git"].iter().any(|ignored| name == *ignored)
}

/// Every file in a folder, by path relative to it. Refuses links: they could reach other files.
fn files(folder: &Path) -> Result<BTreeMap<PathBuf, PathBuf>, String> {
    let mut files = BTreeMap::new();
    let mut waiting = vec![folder.to_owned()];
    while let Some(next) = waiting.pop() {
        for entry in fs::read_dir(&next).map_err(|e| e.to_string())? {
            let entry = entry.map_err(|e| e.to_string())?;
            let (kind, path) = (entry.file_type().map_err(|e| e.to_string())?, entry.path());
            let name = entry.file_name();
            if is_ignored(&name) {
                continue;
            }
            if kind.is_symlink() {
                return Err(format!("Plugin folders can't contain links ({})", name.display()));
            }
            if kind.is_dir() {
                waiting.push(path);
            } else if let Ok(relative) = path.strip_prefix(folder) {
                files.insert(relative.to_owned(), path);
            }
        }
    }
    Ok(files)
}

/// Identifies the exact contents of a plugin folder, the same way version 2 did, so approvals
/// given there still hold.
fn digest(folder: &Path) -> Result<String, String> {
    let mut hash = Sha256::new();
    let mut total = 0;
    for (relative, path) in files(folder)? {
        total += fs::metadata(&path).map_err(|e| e.to_string())?.len();
        if total > MAX_BYTES {
            return Err("The plugin is larger than 50 MB".into());
        }
        hash.update(relative.to_string_lossy().as_bytes());
        hash.update(b"\0");
        hash.update(fs::read(&path).map_err(|e| e.to_string())?);
    }
    Ok(hash.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// A Python 3.9 or newer that is already on this Mac: its program and the folder it lives in.
fn python() -> Option<&'static (PathBuf, PathBuf)> {
    static FOUND: OnceLock<Option<(PathBuf, PathBuf)>> = OnceLock::new();
    const ASK: &str = "import sys; assert sys.version_info >= (3, 9); print(sys.executable); print(sys.base_prefix)";
    FOUND
        .get_or_init(|| {
            // Not /usr/bin/python3: without the developer tools it opens an installer.
            let places = [
                "/opt/homebrew/bin/python3",
                "/usr/local/bin/python3",
                "/Library/Frameworks/Python.framework/Versions/Current/bin/python3",
                "/Library/Developer/CommandLineTools/usr/bin/python3",
                "/Applications/Xcode.app/Contents/Developer/usr/bin/python3",
            ];
            places.iter().filter(|p| Path::new(p).exists()).find_map(|program| {
                let output = Command::new(program).args(["-I", "-c", ASK]).output().ok()?;
                let text = String::from_utf8(output.stdout).ok()?;
                let mut lines = text.lines().map(|l| Path::new(l).canonicalize().ok());
                Some((lines.next()??, lines.next()??))
            })
        })
        .as_ref()
}

impl Plugins {
    pub fn new(dir: PathBuf) -> Self {
        let plugins = Self { dir, found: Mutex::default() };
        plugins.discover();
        plugins
    }

    pub fn folder(&self) -> &Path {
        &self.dir
    }

    pub fn list(&self) -> Vec<Arc<Plugin>> {
        self.found.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    pub fn get(&self, id: &str) -> Option<Arc<Plugin>> {
        self.list().into_iter().find(|p| p.manifest.as_ref().is_ok_and(|m| m.id == id))
    }

    /// The plugin that converts files with this extension, if one is on.
    pub fn for_extension(&self, extension: &str, settings: &Settings) -> Option<Arc<Plugin>> {
        let handles =
            |p: &Plugin| p.manifest.as_ref().is_ok_and(|m| m.file_types.iter().any(|t| t[1..] == *extension));
        self.list().into_iter().find(|p| handles(p) && p.status(settings) == Status::On)
    }

    /// Reads the plugins folder again.
    pub fn discover(&self) {
        let mut folders: Vec<_> = fs::read_dir(&self.dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()) && !e.file_name().to_string_lossy().starts_with('.'))
            .map(|e| e.path())
            .collect();
        folders.sort();
        let mut found: Vec<Plugin> = Vec::new();
        for folder in folders {
            let mut plugin = Plugin::load(&folder);
            if let Ok(manifest) = &plugin.manifest
                && found.iter().any(|p| p.manifest.as_ref().is_ok_and(|m| m.id == manifest.id))
            {
                plugin.manifest = Err(format!("Another plugin already uses the id '{}'", manifest.id));
            }
            found.push(plugin);
        }
        *self.found.lock().unwrap_or_else(PoisonError::into_inner) = found.into_iter().map(Arc::new).collect();
    }

    /// Installs a plugin from its folder or a zip of it. Returns its id.
    pub fn install(&self, source: &Path, replace: bool) -> Result<String, InstallError> {
        fs::create_dir_all(&self.dir)?;
        let staging = tempfile::Builder::new().prefix(".install-").tempdir_in(&self.dir)?;
        let mut folder = staging.path().join("plugin");
        if source.is_dir() {
            // Checked first: a large folder picked by mistake isn't copied.
            Manifest::read(source).map_err(|e| InstallError::Invalid(format!("Not a valid plugin: {e}")))?;
            digest(source).map_err(InstallError::Invalid)?;
            for (relative, path) in files(source).map_err(InstallError::Invalid)? {
                let target = folder.join(relative);
                fs::create_dir_all(target.parent().unwrap_or(&folder))?;
                fs::copy(path, target)?;
            }
        } else {
            unzip(source, &folder)?;
            // A zip may wrap the plugin in one folder.
            if !folder.join("plugin.json").exists()
                && let Some(inner) =
                    fs::read_dir(&folder)?.flatten().map(|e| e.path()).find(|p| p.join("plugin.json").exists())
            {
                folder = inner;
            }
        }
        let plugin = Plugin::load(&folder);
        let id = plugin.manifest.map_err(|e| InstallError::Invalid(format!("Not a valid plugin: {e}")))?.id;
        let target = self.dir.join(&id);
        if target.exists() {
            if !replace {
                return Err(InstallError::Exists(id));
            }
            fs::remove_dir_all(&target)?;
        }
        fs::rename(folder, target)?;
        self.discover();
        Ok(id)
    }

    pub fn remove(&self, plugin: &Plugin) -> io::Result<()> {
        if plugin.folder.parent() != Some(&self.dir) {
            return Err(io::Error::other("The plugin is outside the plugins folder"));
        }
        fs::remove_dir_all(&plugin.folder)?;
        self.discover();
        Ok(())
    }
}

fn unzip(source: &Path, folder: &Path) -> Result<(), InstallError> {
    let invalid =
        |e: zip::result::ZipError| InstallError::Invalid(format!("Choose a plugin folder or a .zip file: {e}"));
    let mut archive = zip::ZipArchive::new(fs::File::open(source)?).map_err(invalid)?;
    let mut left = MAX_BYTES;
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).map_err(invalid)?;
        let name = entry.name().map_err(invalid)?.into_owned();
        let unsafe_path = || InstallError::Invalid(format!("Unsafe path in the zip: {name}"));
        let relative = entry.enclosed_name().ok_or_else(unsafe_path)?;
        if entry.is_symlink() || name.contains("..") {
            return Err(unsafe_path());
        }
        if relative.iter().any(is_ignored) {
            continue;
        }
        let target = folder.join(relative);
        if entry.is_dir() {
            fs::create_dir_all(target)?;
            continue;
        }
        fs::create_dir_all(target.parent().unwrap_or(folder))?;
        // Counts what is really unpacked: the sizes a zip states can be false.
        let copied = io::copy(&mut entry.by_ref().take(left + 1), &mut fs::File::create(target)?)?;
        left = left
            .checked_sub(copied)
            .ok_or_else(|| InstallError::Invalid("The plugin is larger than 50 MB".into()))?;
    }
    Ok(())
}
