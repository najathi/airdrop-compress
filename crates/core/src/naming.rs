//! File names and sizes shown to people.

use unicode_normalization::UnicodeNormalization;

/// File name limit on macOS, Linux and Android, in bytes.
pub const MAX_NAME_BYTES: usize = 255;

/// Shortens a stem so that `stem + suffix` fits the file name limit, keeping whole characters.
pub fn fit_name(stem: &str, suffix: &str) -> String {
    let budget = MAX_NAME_BYTES.saturating_sub(suffix.len());
    if stem.len() <= budget {
        return stem.to_owned();
    }
    let short = stem[..stem.floor_char_boundary(budget)].trim_end();
    if short.is_empty() { "file".to_owned() } else { short.to_owned() }
}

/// `IMG_1286 Beach Day` becomes `img-1286-beach-day`.
pub fn seo_slug(stem: &str) -> String {
    let mut slug = String::new();
    for c in stem.nfkd().filter(char::is_ascii) {
        if c.is_ascii_alphanumeric() {
            slug.push(c.to_ascii_lowercase());
        } else if !slug.is_empty() && !slug.ends_with('-') {
            slug.push('-');
        }
    }
    slug.truncate(80);
    let slug = slug.trim_end_matches('-');
    if slug.is_empty() { "file".to_owned() } else { slug.to_owned() }
}

/// `1536` becomes `1.5 KB`.
/// Counts 1000 bytes as 1 KB, like macOS, Android and iOS do.
pub fn human_size(bytes: u64) -> String {
    if bytes < 1000 {
        return format!("{bytes} B");
    }
    let mut n = bytes as f64 / 1000.0;
    for unit in ["KB", "MB"] {
        if n < 1000.0 {
            return format!("{n:.1} {unit}");
        }
        n /= 1000.0;
    }
    format!("{n:.1} GB")
}

/// Opening one of these can run code or start another app, on one system or another.
const RISKY: [&str; 53] = [
    "app",
    "command",
    "tool",
    "terminal",
    "sh",
    "zsh",
    "bash",
    "csh",
    "pkg",
    "mpkg",
    "dmg",
    "scpt",
    "scptd",
    "applescript",
    "workflow",
    "action",
    "jar",
    "fileloc",
    "webloc",
    "inetloc",
    "url",
    "prefpane",
    "kext",
    "dylib",
    "so",
    "plugin",
    "bundle",
    "exe",
    "com",
    "bat",
    "cmd",
    "msi",
    "msix",
    "appx",
    "scr",
    "pif",
    "lnk",
    "ps1",
    "psm1",
    "vbs",
    "vbe",
    "jse",
    "wsf",
    "wsh",
    "hta",
    "reg",
    "cpl",
    "dll",
    "chm",
    "desktop",
    "deb",
    "rpm",
    "apk",
];

/// Whether files with this extension, without its dot, can run code when opened.
pub fn is_risky(extension: &str) -> bool {
    RISKY.iter().any(|r| r.eq_ignore_ascii_case(extension))
}

/// Turns a file name from another device into one that is safe on every system: never a path,
/// hidden, reserved or too long. `None` if nothing usable is left.
pub fn received_name(name: &str) -> Option<String> {
    let bad = |c: char| c.is_control() || "/\\:*?\"<>|".contains(c);
    // Marks that reverse the reading direction can make `gpj.exe` look like `exe.jpg`.
    let invisible =
        |c: char| matches!(c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
    let clean: String = name.chars().filter(|c| !invisible(*c)).map(|c| if bad(c) { '_' } else { c }).collect();
    let clean = clean.trim_start_matches(['.', ' ']).trim_end_matches(['.', ' ']);
    let (stem, extension) = clean.rsplit_once('.')?;
    let stem = stem.trim_end();
    if stem.is_empty() || extension.is_empty() || extension.len() > 32 {
        return None;
    }
    let first = stem.split('.').next().unwrap_or_default().trim_end().to_ascii_lowercase();
    let numbered = |s: &str| matches!(s.strip_prefix("com").or(s.strip_prefix("lpt")), Some(n) if n.len() == 1);
    let reserved = matches!(first.as_str(), "con" | "prn" | "aux" | "nul") || numbered(&first);
    let stem = if reserved { format!("_{stem}") } else { stem.to_owned() };
    // Room for a number, in case the name is taken.
    Some(format!("{}.{extension}", fit_name(&stem, &format!("-9999.{extension}"))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugs_match_version_2() {
        assert_eq!(seo_slug("IMG_1286 Beach Day"), "img-1286-beach-day");
        assert_eq!(seo_slug("Café  Été!"), "cafe-ete");
        assert_eq!(seo_slug("写真"), "file");
        assert_eq!(seo_slug(&"a".repeat(200)).len(), 80);
    }

    #[test]
    fn long_names_keep_whole_characters() {
        let name = fit_name(&"é".repeat(200), "-9999.webp");
        assert!(name.len() + "-9999.webp".len() <= MAX_NAME_BYTES);
        assert!(name.chars().all(|c| c == 'é'));
        assert_eq!(fit_name("short", ".webp"), "short");
    }

    #[test]
    fn sizes_read_naturally() {
        assert_eq!(human_size(12), "12 B");
        assert_eq!(human_size(1500), "1.5 KB");
        assert_eq!(human_size(5_000_000), "5.0 MB");
        assert_eq!(human_size(3_000_000_000), "3.0 GB");
    }

    #[test]
    fn names_from_other_devices_are_made_safe() {
        let safe = |name| received_name(name).unwrap_or_default();
        assert_eq!(safe("Beach Day.webp"), "Beach Day.webp");
        assert_eq!(safe("写真-1.webp"), "写真-1.webp");
        assert_eq!(safe("../../.ssh/keys.md"), "_.._.ssh_keys.md");
        assert_eq!(safe("C:\\Users\\a.md"), "C__Users_a.md");
        assert_eq!(safe(".zshrc.md"), "zshrc.md");
        assert_eq!(safe("a.md. . "), "a.md");
        assert_eq!(safe("con.md"), "_con.md");
        assert_eq!(safe("COM1.x.md"), "_COM1.x.md");
        assert_eq!(safe("company.md"), "company.md");
        assert_eq!(safe("a\u{202e}gpj.exe"), "agpj.exe");
        assert_eq!(safe("a\0b\n.md"), "a_b_.md");
        assert!(safe(&format!("{}.md", "é".repeat(300))).len() <= MAX_NAME_BYTES - 5);
        for nothing in ["", ".", "..", ".md", "/", "name", "a."] {
            assert_eq!(received_name(nothing), None, "{nothing}");
        }
        assert!(is_risky("EXE") && is_risky("command") && !is_risky("webp"));
    }
}
