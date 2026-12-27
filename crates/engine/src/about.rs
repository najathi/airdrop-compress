//! Facts about the app and its author. Everything that shows them reads them from here.

pub const APP_NAME: &str = "Dropfold";
pub const BUNDLE_ID: &str = "com.najathi.dropfold";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const AUTHOR: &str = "Najathi";
pub const CONTACT_EMAIL: &str = "najathi777@gmail.com";
pub const REPOSITORY: &str = "https://github.com/najathi/airdrop-compress";
pub const WEBSITE: &str = "https://najathi.github.io/airdrop-compress/";

/// An email to the author with a checklist to fill in.
pub fn inquiry_link() -> String {
    let body = format!(
        "Hi {AUTHOR},\n\nI'm interested in (delete what doesn't apply):\n- Custom app development\n\
         - Business-specific features or integrations\n- Custom automation\n\
         - Enterprise requirements / bulk deployment\n- Partnership or collaboration\n\
         - Technical support or consulting\n\nCompany / name:\nWhat I need:\nTimeline:\n\
         Budget (optional):\n\nSent from {APP_NAME} {VERSION}"
    );
    let mut link = format!("mailto:{CONTACT_EMAIL}?subject=Business%20inquiry%20-%20{APP_NAME}&body=");
    for byte in body.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            link.push(byte as char);
        } else {
            link.push_str(&format!("%{byte:02X}"));
        }
    }
    link
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_inquiry_link_is_escaped() {
        let link = super::inquiry_link();
        assert!(link.starts_with("mailto:"));
        assert!(link.contains("Hi%20Najathi%2C%0A%0AI%27m%20interested"));
        assert!(!link.contains([' ', '\n']));
    }
}
