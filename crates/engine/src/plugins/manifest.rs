//! `plugin.json`: what a plugin is, does and asks for.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;

use super::PERMISSIONS;
use crate::about::VERSION;

const API_VERSION: u64 = 1;
const MAX_TIMEOUT: u64 = 600;
/// Opening one of these can run code or start another app, so no plugin may make them.
const FORBIDDEN: [&str; 27] = [
    ".app",
    ".command",
    ".tool",
    ".terminal",
    ".sh",
    ".zsh",
    ".bash",
    ".csh",
    ".pkg",
    ".mpkg",
    ".dmg",
    ".scpt",
    ".scptd",
    ".applescript",
    ".workflow",
    ".action",
    ".jar",
    ".fileloc",
    ".webloc",
    ".inetloc",
    ".url",
    ".prefpane",
    ".kext",
    ".dylib",
    ".so",
    ".plugin",
    ".bundle",
];

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Bool,
    Int { min: i64, max: i64 },
    Text,
    Choice(Vec<String>),
}

#[derive(Clone, Debug)]
pub struct Setting {
    pub key: String,
    pub label: String,
    pub help: String,
    pub kind: Kind,
    pub default: Option<Value>,
}

#[derive(Clone, Debug)]
pub struct Manifest {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub author: String,
    pub file_types: Vec<String>,
    pub outputs: Vec<String>,
    pub permissions: Vec<String>,
    pub settings: Vec<Setting>,
    pub(super) entry: String,
    pub(super) timeout: u64,
    api_version: u64,
    min_app_version: [u64; 3],
}

impl Setting {
    pub fn accepts(&self, value: &Value) -> bool {
        match &self.kind {
            Kind::Bool => value.is_boolean(),
            Kind::Int { min, max } => value.as_i64().is_some_and(|v| (*min..=*max).contains(&v)),
            Kind::Text => value.as_str().is_some_and(|v| v.len() <= 2000),
            Kind::Choice(options) => value.as_str().is_some_and(|v| options.iter().any(|o| o == v)),
        }
    }

    fn read(raw: &Value) -> Result<Self, String> {
        let key = raw["key"].as_str().unwrap_or("");
        let plain = key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
        if !plain || key.len() > 41 || !key.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_') {
            return Err("each setting needs a 'key' made of letters, digits or underscores".into());
        }
        let text = |field: &str| match raw.get(field) {
            None => Ok(String::new()),
            Some(Value::String(text)) if text.chars().count() <= 200 => Ok(text.clone()),
            Some(_) => Err(format!("setting '{key}': '{field}' must be text (200 characters at most)")),
        };
        let bound = |field: &str, default| match raw.get(field) {
            None => Ok(default),
            Some(v) => v.as_i64().ok_or_else(|| format!("setting '{key}': '{field}' must be a whole number")),
        };
        let kind = match raw["type"].as_str() {
            Some("bool") => Kind::Bool,
            Some("int") => Kind::Int { min: bound("min", i64::MIN)?, max: bound("max", i64::MAX)? },
            Some("string") => Kind::Text,
            Some("choice") => {
                let options = strings(raw, "options").ok().filter(|o| !o.is_empty());
                Kind::Choice(
                    options.ok_or_else(|| format!("setting '{key}' needs 'options': a list of text values"))?,
                )
            }
            _ => return Err(format!("setting '{key}' needs a 'type' of bool, int, string or choice")),
        };
        let (label, help) = (text("label")?, text("help")?);
        let label = if label.is_empty() { key.to_owned() } else { label };
        let setting = Self { key: key.to_owned(), label, help, kind, default: raw.get("default").cloned() };
        if setting.default.as_ref().is_some_and(|d| !setting.accepts(d)) {
            return Err(format!("setting '{key}': 'default' doesn't match its type"));
        }
        Ok(setting)
    }
}

fn strings(raw: &Value, key: &str) -> Result<Vec<String>, String> {
    let Some(value) = raw.get(key) else { return Ok(Vec::new()) };
    let list = value.as_array().and_then(|l| l.iter().map(|v| v.as_str().map(str::to_owned)).collect());
    list.ok_or_else(|| format!("'{key}' must be a list of text values"))
}

fn text(raw: &Value, key: &str, default: &str) -> Result<String, String> {
    match raw.get(key) {
        None => Ok(default.to_owned()),
        Some(value) => value.as_str().map(str::to_owned).ok_or_else(|| format!("'{key}' must be text")),
    }
}

fn whole(raw: &Value, key: &str, default: u64) -> Result<u64, String> {
    raw.get(key).map_or(Ok(default), |v| v.as_u64().ok_or_else(|| format!("'{key}' must be a whole number")))
}

fn version(text: &str, key: &str) -> Result<[u64; 3], String> {
    let parts: Option<Vec<u64>> = text.split('.').map(|p| p.parse().ok()).collect();
    parts.and_then(|p| p.try_into().ok()).ok_or_else(|| format!("'{key}' must look like 1.0.0"))
}

fn extensions(raw: &Value, key: &str) -> Result<Vec<String>, String> {
    let list: Vec<_> = strings(raw, key)?.iter().map(|e| e.to_lowercase()).collect();
    let valid = |e: &String| {
        e.strip_prefix('.')
            .is_some_and(|e| (1..=10).contains(&e.len()) && e.bytes().all(|b| b.is_ascii_alphanumeric()))
    };
    if list.is_empty() || !list.iter().all(valid) {
        return Err(format!("'{key}' must list extensions like \".svg\""));
    }
    Ok(list)
}

impl Manifest {
    pub fn read(folder: &Path) -> Result<Self, String> {
        let text_of_file =
            fs::read_to_string(folder.join("plugin.json")).map_err(|e| format!("plugin.json can't be read: {e}"))?;
        let raw: Value =
            serde_json::from_str(&text_of_file).map_err(|e| format!("plugin.json can't be read: {e}"))?;

        let id = text(&raw, "id", "")?;
        let plain = id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
        if !(2..=41).contains(&id.len()) || !plain || id.starts_with('-') {
            return Err("'id' must be 2-41 lowercase letters, digits or dashes".into());
        }
        let outputs = extensions(&raw, "outputs")?;
        if let Some(bad) = outputs.iter().find(|o| FORBIDDEN.contains(&o.as_str())) {
            return Err(format!("plugins may not create {bad} files (they can run code)"));
        }
        let permissions = strings(&raw, "permissions")?;
        if let Some(bad) = permissions.iter().find(|p| !PERMISSIONS.iter().any(|(known, _)| known == p)) {
            return Err(format!("unknown permission: {bad}"));
        }
        let timeout = whole(&raw, "timeout", 120)?;
        if !(1..=MAX_TIMEOUT).contains(&timeout) {
            return Err(format!("'timeout' must be 1-{MAX_TIMEOUT} seconds"));
        }
        let entry = text(&raw, "entry", "plugin.py")?;
        let inside = folder.canonicalize().and_then(|f| Ok((f.clone(), f.join(&entry).canonicalize()?)));
        let usable = |(f, e): (PathBuf, PathBuf)| {
            let part = e.strip_prefix(f).is_ok_and(|e| !e.iter().any(super::is_ignored));
            part && e.is_file() && e.extension().is_some_and(|x| x == "py")
        };
        if !inside.is_ok_and(usable) {
            return Err(format!("entry file '{entry}' must be a .py file inside the plugin folder"));
        }
        let number = text(&raw, "version", "0.0.0")?;
        version(&number, "version")?;
        let settings = raw
            .get("settings")
            .map_or(Ok(&[][..]), |s| s.as_array().map(Vec::as_slice).ok_or("'settings' must be a list"))?;
        Ok(Self {
            name: text(&raw, "name", &id)?,
            description: text(&raw, "description", "")?,
            author: text(&raw, "author", "")?,
            file_types: extensions(&raw, "file_types")?,
            settings: settings.iter().map(Setting::read).collect::<Result<_, _>>()?,
            api_version: whole(&raw, "api_version", 0)?,
            min_app_version: version(&text(&raw, "min_app_version", "0.0.0")?, "min_app_version")?,
            version: number,
            id,
            outputs,
            permissions,
            entry,
            timeout,
        })
    }

    /// Why this valid plugin can't run in this version of the app.
    pub fn incompatible(&self) -> Option<String> {
        if self.api_version != API_VERSION {
            return Some(format!("Needs plugin API {}; this app has {API_VERSION}", self.api_version));
        }
        let [a, b, c] = self.min_app_version;
        let current = version(VERSION.split('-').next().unwrap_or(VERSION), "version").unwrap_or_default();
        (self.min_app_version > current).then(|| format!("Needs Dropfold {a}.{b}.{c} or newer"))
    }
}
