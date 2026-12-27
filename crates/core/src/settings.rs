//! User settings. The JSON layout is the one version 2 (AirDrop Compress) wrote,
//! so an upgraded app reads the existing `settings.json` as it is.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

pub const SCHEMA_VERSION: u32 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    Auto,
    Webp,
    Avif,
    Jpeg,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Effort {
    Fast,
    Balanced,
    Best,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Metadata {
    Keep,
    NoLocation,
    Strip,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Color {
    Keep,
    Srgb,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct General {
    /// Empty means automatic.
    pub watch_folder: String,
    /// A folder name inside the watch folder, or an absolute path.
    pub output_folder: String,
    pub skip_web_downloads: bool,
    pub notifications: bool,
    pub launch_at_login: bool,
    pub workers: u32,
    pub check_for_updates: bool,
    pub paused: bool,
}

impl Default for General {
    fn default() -> Self {
        Self {
            watch_folder: String::new(),
            // Unchanged from version 2, so results keep landing in the same folder.
            output_folder: "airdrop-compress".into(),
            skip_web_downloads: true,
            notifications: true,
            launch_at_login: true,
            workers: 2,
            check_for_updates: true,
            paused: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Images {
    pub enabled: bool,
    pub format: Format,
    pub webp_quality: u32,
    pub avif_quality: u32,
    pub jpeg_quality: u32,
    pub effort: Effort,
    pub png_lossless: bool,
    /// 0 turns the target off.
    pub target_size_kb: u32,
    /// Longest edge in pixels; 0 keeps the size.
    pub max_dimension: u32,
    pub responsive_widths: Vec<u32>,
    pub metadata: Metadata,
    pub color: Color,
    pub seo_filenames: bool,
    pub jpeg_fallback: bool,
    pub jpeg_progressive: bool,
    pub skip_if_larger: bool,
}

impl Default for Images {
    fn default() -> Self {
        Self {
            enabled: true,
            format: Format::Webp,
            webp_quality: 80,
            avif_quality: 60,
            jpeg_quality: 82,
            effort: Effort::Balanced,
            png_lossless: false,
            target_size_kb: 0,
            max_dimension: 0,
            responsive_widths: Vec::new(),
            metadata: Metadata::Keep,
            color: Color::Keep,
            seo_filenames: false,
            jpeg_fallback: false,
            jpeg_progressive: true,
            skip_if_larger: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Documents {
    pub enabled: bool,
    pub max_size_mb: u32,
}

impl Default for Documents {
    fn default() -> Self {
        Self { enabled: true, max_size_mb: 100 }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub general: General,
    pub images: Images,
    pub documents: Documents,
    /// Plugin id to its enabled flag, approval and settings; owned by the plugin manager.
    pub plugins: Map<String, Value>,
    pub version: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            general: General::default(),
            images: Images::default(),
            documents: Documents::default(),
            plugins: Map::new(),
            version: SCHEMA_VERSION,
        }
    }
}

#[derive(Debug, thiserror::Error, PartialEq)]
#[error("{}", .0.join("; "))]
pub struct ValidationError(pub Vec<String>);

const SECTIONS: [&str; 3] = ["general", "images", "documents"];

/// Inclusive limits of the numeric settings.
fn range(section: &str, key: &str) -> Option<(u64, u64)> {
    Some(match (section, key) {
        ("general", "workers") => (1, 8),
        ("images", "webp_quality" | "avif_quality" | "jpeg_quality") => (1, 100),
        ("images", "target_size_kb") => (0, 100_000),
        ("images", "max_dimension") => (0, 16_383),
        ("documents", "max_size_mb") => (1, 2000),
        _ => return None,
    })
}

const WIDTHS: std::ops::RangeInclusive<u64> = 16..=8192;

/// Version 2 accepted `80.0` as a whole number, so files may contain it.
fn whole(value: &Value) -> Option<u64> {
    value.as_u64().or_else(|| value.as_f64().filter(|f| f.fract() == 0.0 && *f >= 0.0).map(|f| f as u64))
}

/// Checks one value and returns it in canonical form.
fn check(section: &str, key: &str, value: &Value) -> Result<Value, String> {
    let name = format!("{section}.{key}");
    if key == "responsive_widths" {
        let error = || format!("{name} values must be between {} and {}", WIDTHS.start(), WIDTHS.end());
        let items = value.as_array().ok_or_else(|| format!("{name} must be a list"))?;
        let mut widths = items
            .iter()
            .map(|v| v.as_u64().filter(|w| WIDTHS.contains(w)).ok_or_else(error))
            .collect::<Result<Vec<_>, _>>()?;
        widths.sort_unstable();
        widths.dedup();
        return Ok(widths.into());
    }
    if let Some((min, max)) = range(section, key) {
        if !value.is_number() || value.as_f64().is_some_and(|f| f.fract() != 0.0) {
            return Err(format!("{name} must be a whole number"));
        }
        return match whole(value) {
            Some(n) if (min..=max).contains(&n) => Ok(n.into()),
            _ => Err(format!("{name} must be between {min} and {max}")),
        };
    }
    Ok(match value {
        Value::String(s) => Value::String(s.trim().to_owned()),
        other => other.clone(),
    })
}

impl Settings {
    /// Applies a partial update such as `{"images": {"format": "avif"}}`.
    /// Nothing changes unless every value is valid.
    pub fn patched(&self, patch: &Value) -> Result<Self, ValidationError> {
        let (settings, errors) = self.merge(patch);
        if errors.is_empty() { Ok(settings) } else { Err(ValidationError(errors)) }
    }

    /// Reads a settings file. Invalid or unknown values are reported and replaced by defaults,
    /// so one bad value never costs the user the rest of their settings.
    pub fn load(json: &str) -> (Self, Vec<String>) {
        match serde_json::from_str::<Value>(json) {
            Ok(value @ Value::Object(_)) => Self::default().merge(&value),
            Ok(_) => (Self::default(), vec!["settings must be an object".into()]),
            Err(e) => (Self::default(), vec![format!("settings aren't valid JSON: {e}")]),
        }
    }

    /// Takes over what is valid in a patch from another device, which may run another version.
    pub fn accepting(&self, patch: &Value) -> Self {
        self.merge(patch).0
    }

    fn merge(&self, patch: &Value) -> (Self, Vec<String>) {
        let mut errors = Vec::new();
        let mut settings = self.clone();
        for section in SECTIONS {
            let Some(values) = patch.get(section) else { continue };
            let Some(values) = values.as_object() else {
                errors.push(format!("{section} must be an object"));
                continue;
            };
            for (key, value) in values {
                match check(section, key, value) {
                    Ok(value) => {
                        if let Err(e) = settings.set(section, key, value) {
                            errors.push(e);
                        }
                    }
                    Err(e) => errors.push(e),
                }
            }
        }
        if let Some(Value::Object(plugins)) = patch.get("plugins") {
            settings.plugins = plugins.clone();
        }
        (settings, errors)
    }

    fn set(&mut self, section: &str, key: &str, value: Value) -> Result<(), String> {
        fn put<T: Serialize + for<'de> Deserialize<'de>>(
            target: &mut T,
            section: &str,
            key: &str,
            value: Value,
        ) -> Result<(), String> {
            let mut all = serde_json::to_value(&*target).map_err(|e| e.to_string())?;
            let slot = all.get_mut(key).ok_or_else(|| format!("Unknown setting {section}.{key}"))?;
            *slot = value;
            *target = serde_json::from_value(all).map_err(|e| format!("{section}.{key}: {e}"))?;
            Ok(())
        }
        match section {
            "general" => put(&mut self.general, section, key, value),
            "images" => put(&mut self.images, section, key, value),
            _ => put(&mut self.documents, section, key, value),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_a_version_2_file() {
        let file = json!({
            "general": {"watch_folder": "/tmp/in", "workers": 4, "paused": true},
            "images": {"format": "auto", "metadata": "no_location", "responsive_widths": [800, 320, 800]},
            "plugins": {"svg-minify": {"enabled": true}},
            "version": 1
        });
        let (s, errors) = Settings::load(&file.to_string());
        assert_eq!(errors, Vec::<String>::new());
        assert_eq!(s.general.workers, 4);
        assert!(s.general.paused);
        assert_eq!(s.images.format, Format::Auto);
        assert_eq!(s.images.metadata, Metadata::NoLocation);
        assert_eq!(s.images.responsive_widths, [320, 800]);
        assert!(s.plugins.contains_key("svg-minify"));
        assert_eq!(s.general.output_folder, "airdrop-compress");
    }

    #[test]
    fn one_bad_value_does_not_lose_the_others() {
        let (s, errors) = Settings::load(r#"{"images":{"webp_quality":900,"avif_quality":50,"old":1}}"#);
        assert_eq!(s.images.webp_quality, 80);
        assert_eq!(s.images.avif_quality, 50);
        assert_eq!(errors.len(), 2);
    }

    #[test]
    fn updates_are_all_or_nothing() {
        let s = Settings::default();
        let bad = s.patched(&json!({"images": {"format": "gif", "webp_quality": 70}}));
        assert!(bad.is_err());
        let good = s.patched(&json!({"images": {"format": "avif"}})).unwrap();
        assert_eq!(good.images.format, Format::Avif);
        assert_eq!(good.images.webp_quality, 80);
    }

    #[test]
    fn rejects_wrong_types() {
        let s = Settings::default();
        for patch in [
            json!({"general": {"workers": true}}),
            json!({"general": {"workers": 2.5}}),
            json!({"general": {"workers": 0}}),
            json!({"general": {"paused": "yes"}}),
            json!({"general": []}),
            json!({"images": {"responsive_widths": [1]}}),
        ] {
            assert!(s.patched(&patch).is_err(), "{patch}");
        }
        assert_eq!(s.patched(&json!({"general": {"workers": 3.0}})).unwrap().general.workers, 3);
    }

    #[test]
    fn round_trips() {
        let s = Settings::default();
        let (again, errors) = Settings::load(&serde_json::to_string(&s).unwrap());
        assert_eq!((again, errors), (s, vec![]));
    }
}
