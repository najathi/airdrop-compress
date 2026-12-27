//! The converters for the web app. They run inside the visitor's browser; no file leaves it.
//!
//! Called from a web worker, which is restarted after a panic, so one bad file can't affect
//! the next.

use dropfold_core::documents;
use dropfold_core::images::{self, ImageError};
use dropfold_core::naming::seo_slug;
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
    let (stem, extension) = name.rsplit_once('.').unwrap_or((name, ""));
    let extension = extension.to_lowercase();
    if images::EXTENSIONS.contains(&extension.as_str()) {
        let done = images::convert(data, &extension, &settings.images).map_err(|e| match e {
            ImageError::Skip(reason) => JsError::new(&reason),
            e => JsError::new(&e.to_string()),
        })?;
        let stem = if settings.images.seo_filenames { seo_slug(stem) } else { stem.to_owned() };
        return Ok(done
            .outputs
            .into_iter()
            .map(|o| File { name: format!("{stem}{}", o.suffix), data: o.data })
            .collect());
    }
    if !documents::MARKDOWN_EXTENSIONS.contains(&extension.as_str()) && documents::code_language(&extension).is_none()
    {
        return Err(JsError::new(&format!("No converter for .{extension} files")));
    }
    documents::check_archive(&extension, std::io::Cursor::new(data))?;
    let text = documents::to_markdown(data, name)?;
    Ok(vec![File { name: format!("{stem}.md"), data: text.into_bytes() }])
}
