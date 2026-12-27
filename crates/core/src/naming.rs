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
pub fn human_size(bytes: u64) -> String {
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut n = bytes as f64 / 1024.0;
    for unit in ["KB", "MB"] {
        if n < 1024.0 {
            return format!("{n:.1} {unit}");
        }
        n /= 1024.0;
    }
    format!("{n:.1} GB")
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
        assert_eq!(human_size(1536), "1.5 KB");
        assert_eq!(human_size(5 * 1024 * 1024), "5.0 MB");
        assert_eq!(human_size(3 << 30), "3.0 GB");
    }
}
