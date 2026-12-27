//! One file in, finished files out: all that the web and phone apps need.

use std::io::Cursor;

use crate::settings::Settings;
use crate::{documents, images, naming};

#[derive(Debug, PartialEq)]
pub struct File {
    pub name: String,
    pub data: Vec<u8>,
}

/// Converts one file by its name's extension. The error is text for the user.
pub fn convert(name: &str, data: &[u8], settings: &Settings) -> Result<Vec<File>, String> {
    let (stem, extension) = name.rsplit_once('.').unwrap_or((name, ""));
    let extension = extension.to_lowercase();
    if images::EXTENSIONS.contains(&extension.as_str()) {
        let done = images::convert(data, &extension, &settings.images).map_err(|e| e.to_string())?;
        let stem = if settings.images.seo_filenames { naming::seo_slug(stem) } else { stem.to_owned() };
        let file = |o: images::Output| File { name: format!("{stem}{}", o.suffix), data: o.data };
        return Ok(done.outputs.into_iter().map(file).collect());
    }
    if !documents::MARKDOWN_EXTENSIONS.contains(&extension.as_str()) && documents::code_language(&extension).is_none()
    {
        return Err(if extension.is_empty() {
            "The file name has no ending, so its type isn't known".into()
        } else {
            format!("No converter for .{extension} files")
        });
    }
    documents::check_archive(&extension, Cursor::new(data)).map_err(|e| e.to_string())?;
    let text = documents::to_markdown(data, name).map_err(|e| e.to_string())?;
    Ok(vec![File { name: format!("{stem}.md"), data: text.into_bytes() }])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_by_extension() {
        let settings = Settings::default();
        let made = convert("Notes.TXT", b"hello", &settings).unwrap();
        assert_eq!(made, [File { name: "Notes.md".into(), data: b"hello\n".to_vec() }]);
        assert_eq!(convert("clip.mov", b"x", &settings).unwrap_err(), "No converter for .mov files");
        assert!(convert("photo.png", b"x", &settings).unwrap_err().contains("damaged"));
        assert!(convert("noending", b"x", &settings).is_err());
    }
}
