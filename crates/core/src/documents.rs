//! Document conversion to Markdown.
//!
//! Received files can come from anyone, so desktop apps call [`to_markdown`] in a separate,
//! restricted process. Nothing here starts programs or uses the network.

use std::io::{Read, Seek};

/// Converted by MarkItDown's rules.
pub const MARKDOWN_EXTENSIONS: [&str; 18] = [
    "pdf", "docx", "pptx", "xlsx", "xls", "csv", "html", "htm", "xhtml", "json", "txt", "text", "md", "markdown",
    "epub", "ipynb", "msg", "zip",
];
/// Older formats that need the system's own converter first (macOS `textutil`).
pub const LEGACY_EXTENSIONS: [&str; 5] = ["doc", "rtf", "odt", "webarchive", "wordml"];
/// Plain text kept as it is, in a code block: extension and highlighting language.
pub const CODE_EXTENSIONS: [(&str, &str); 32] = [
    ("py", "python"),
    ("js", "javascript"),
    ("ts", "typescript"),
    ("jsx", "jsx"),
    ("tsx", "tsx"),
    ("sh", "bash"),
    ("zsh", "bash"),
    ("sql", "sql"),
    ("php", "php"),
    ("rb", "ruby"),
    ("go", "go"),
    ("java", "java"),
    ("kt", "kotlin"),
    ("swift", "swift"),
    ("c", "c"),
    ("h", "c"),
    ("cpp", "cpp"),
    ("cs", "csharp"),
    ("rs", "rust"),
    ("css", "css"),
    ("scss", "scss"),
    ("xml", "xml"),
    ("yaml", "yaml"),
    ("yml", "yaml"),
    ("toml", "toml"),
    ("ini", "ini"),
    ("env", ""),
    ("log", ""),
    ("tex", "latex"),
    ("vcf", ""),
    ("ics", ""),
    ("jsonl", "json"),
];
const ARCHIVES: [&str; 6] = ["zip", "docx", "pptx", "xlsx", "epub", "odt"];

const MAX_UNPACKED: u64 = 300 << 20;
const MAX_ENTRIES: usize = 5000;
/// Suspicious when a file expands this many times, to more than [`RATIO_FROM`].
const MAX_RATIO: u64 = 200;
const RATIO_FROM: u64 = 20 << 20;

#[derive(Debug, thiserror::Error, PartialEq)]
pub enum DocumentError {
    /// Nothing went wrong, but there is nothing to convert.
    #[error("{0}")]
    Skip(String),
    #[error("This file couldn't be read as a document - it may be damaged or a different format")]
    Unreadable,
}

/// The highlighting language of a plain-text file, if `extension` is one.
pub fn code_language(extension: &str) -> Option<&'static str> {
    CODE_EXTENSIONS.iter().find(|(e, _)| *e == extension).map(|(_, language)| *language)
}

/// Refuses archives that would expand to an unsafe size ("zip bombs").
pub fn check_archive(extension: &str, file: impl Read + Seek) -> Result<(), DocumentError> {
    if !ARCHIVES.contains(&extension) {
        return Ok(());
    }
    // Not an archive after all: the converter gives the right message.
    let Ok(mut archive) = zip::ZipArchive::new(file) else { return Ok(()) };
    if archive.len() > MAX_ENTRIES {
        return Err(DocumentError::Skip(format!("Contains {} files - skipped for safety", archive.len())));
    }
    let (mut unpacked, mut packed) = (0u64, 0u64);
    for index in 0..archive.len() {
        let entry = archive.by_index_raw(index).map_err(|_| DocumentError::Skip("Damaged archive".into()))?;
        unpacked = unpacked.saturating_add(entry.size());
        packed = packed.saturating_add(entry.compressed_size());
    }
    if unpacked > MAX_UNPACKED || (unpacked > RATIO_FROM && unpacked / packed.max(1) > MAX_RATIO) {
        let size = unpacked >> 20;
        return Err(DocumentError::Skip(format!("Expands to {size} MB when unpacked - skipped for safety")));
    }
    Ok(())
}

/// Removes trailing spaces, page breaks and runs of blank lines.
fn tidy(text: &str) -> String {
    let text = text.replace("\r\n", "\n").replace(['\r', '\x0c'], "\n");
    let mut out = String::with_capacity(text.len() + 1);
    let mut blank = 0;
    for line in text.split('\n').map(str::trim_end) {
        blank = if line.is_empty() { blank + 1 } else { 0 };
        if blank < 2 {
            out.push_str(line);
            out.push('\n');
        }
    }
    let mut out = out.trim().to_owned();
    out.push('\n');
    out
}

/// Converts a document. `name` is its file name; the extension decides how it is read.
pub fn to_markdown(data: &[u8], name: &str) -> Result<String, DocumentError> {
    let extension = name.rsplit_once('.').map_or(String::new(), |(_, e)| e.to_ascii_lowercase());
    let text = if let Some(language) = code_language(&extension) {
        let body = String::from_utf8_lossy(data);
        let mut fence = "```".to_owned();
        while body.contains(&fence) {
            fence.push('`');
        }
        format!("# {name}\n\n{fence}{language}\n{}\n{fence}\n", body.trim_end())
    } else {
        let info = markitdown_core::StreamInfo::from_path(name);
        let options = markitdown_core::Options {
            exiftool_path: Some(String::new()), // never start other programs
            max_unzipped_bytes: Some(MAX_UNPACKED),
            max_zip_depth: Some(4),
            ..Default::default()
        };
        markitdown_core::convert(data, &info, &options).map_err(|e| match e {
            markitdown_core::Error::Limit(_) => {
                DocumentError::Skip("Too large when unpacked - skipped for safety".into())
            }
            _ => DocumentError::Unreadable,
        })?
    };
    let text = tidy(&text);
    if text.trim().is_empty() {
        return Err(DocumentError::Skip("No text found - a scanned or image-only document?".into()));
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, Write};

    #[test]
    fn wraps_code_safely() {
        let text = to_markdown(b"print('```')\n\n", "a.PY").unwrap();
        assert_eq!(text, "# a.PY\n\n````python\nprint('```')\n````\n");
        assert_eq!(code_language("markdown"), None);
    }

    #[test]
    fn converts_text_formats() {
        assert_eq!(to_markdown(b"a,b\n1,2\n", "t.csv").unwrap(), "| a | b |\n| --- | --- |\n| 1 | 2 |\n");
        assert_eq!(to_markdown(b"<h1>Hi</h1><p>You</p>", "t.html").unwrap(), "# Hi\n\nYou\n");
        assert_eq!(tidy("a  \r\n\r\n\r\n\r\nb\x0c"), "a\n\nb\n");
    }

    #[test]
    fn explains_what_cannot_be_converted() {
        assert!(matches!(to_markdown(b"  \n", "t.txt"), Err(DocumentError::Skip(_))));
        assert_eq!(to_markdown(b"%PDF-1.4 broken", "t.docx"), Err(DocumentError::Unreadable));
    }

    fn archive(entries: usize, bytes: usize) -> Vec<u8> {
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        for i in 0..entries {
            zip.start_file(format!("{i}.txt"), options).unwrap();
            zip.write_all(&vec![0; bytes]).unwrap();
        }
        zip.finish().unwrap().into_inner()
    }

    #[test]
    fn refuses_zip_bombs() {
        assert_eq!(check_archive("zip", Cursor::new(archive(3, 100))), Ok(()));
        assert!(check_archive("docx", Cursor::new(archive(1, 30 << 20))).is_err());
        assert!(check_archive("zip", Cursor::new(archive(5001, 1))).is_err());
        assert_eq!(check_archive("pdf", Cursor::new(archive(5001, 1))), Ok(()));
    }
}
