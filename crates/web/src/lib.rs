//! The converters for the web app. They run inside the visitor's browser; no file leaves it.
//!
//! Called from a web worker, which is restarted after a panic, so one bad file can't affect
//! the next.

use dropfold_core::settings::Settings;
use wasm_bindgen::prelude::*;

/// One finished file.
#[wasm_bindgen(getter_with_clone)]
pub struct File {
    pub name: String,
    pub data: Vec<u8>,
}

/// Converts one file with settings in the layout of `settings.json`. Throws the reason as text.
#[wasm_bindgen]
pub fn convert(name: &str, data: &[u8], settings: &str) -> Result<Vec<File>, JsError> {
    let (settings, _) = Settings::load(settings);
    let made = dropfold_core::convert::convert(name, data, &settings).map_err(|e| JsError::new(&e))?;
    Ok(made.into_iter().map(|f| File { name: f.name, data: f.data }).collect())
}
