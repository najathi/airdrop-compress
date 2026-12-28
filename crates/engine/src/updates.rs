//! Looks for a newer release on GitHub. Nothing about the user is sent.

use std::process::{Command, Stdio};

use serde_json::Value;

use crate::about::{REPOSITORY, VERSION};

#[derive(Clone, Debug, PartialEq)]
pub struct Update {
    pub version: String,
    pub page: String,
}

/// Pages of this GitHub account. Not the project's own address: versions 3.0.0 and 3.1.0 checked
/// that, and stopped noticing updates when the project was renamed.
const OWNER: &str = "https://github.com/najathi/";

/// `v3.1.0-beta.2` becomes `([3, 1, 0], false)`; a finished release sorts after its previews.
fn parse(version: &str) -> Option<([u64; 3], bool)> {
    let version = version.trim().trim_start_matches('v');
    let (numbers, preview) = version.split_once('-').map_or((version, false), |(n, _)| (n, true));
    let mut parts = numbers.split('.').map(|p| p.parse().ok());
    let parsed = [parts.next()??, parts.next()??, parts.next()??];
    parts.next().is_none().then_some((parsed, !preview))
}

fn newer(release: &Value) -> Option<Update> {
    let version = release["tag_name"].as_str()?;
    let page = release["html_url"].as_str()?;
    // Only ever send the user to pages of this account.
    if !page.starts_with(OWNER) || parse(version)? <= parse(VERSION)? {
        return None;
    }
    Some(Update { version: version.trim_start_matches('v').to_owned(), page: page.to_owned() })
}

/// The latest release if it is newer than this app. Uses the system's `curl`, which keeps a
/// whole HTTP and TLS stack out of the app.
pub fn check() -> Result<Option<Update>, String> {
    let address = REPOSITORY.replace("https://github.com/", "https://api.github.com/repos/") + "/releases/latest";
    let mut command = Command::new("curl");
    command.args(["--silent", "--fail", "--location", "--proto", "=https", "--max-time", "15"]);
    command.args(["--max-filesize", "2000000", "--user-agent", "Dropfold", &address]).stdin(Stdio::null());
    crate::platform::no_console(&mut command);
    let output = command.output().map_err(|e| format!("Couldn't check for updates: {e}"))?;
    if !output.status.success() {
        return Err("Couldn't reach GitHub to check for updates".into());
    }
    let release = serde_json::from_slice(&output.stdout).map_err(|_| "GitHub's answer wasn't understood")?;
    Ok(newer(&release))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn versions_are_ordered() {
        assert!(parse("v3.0.0") > parse("3.0.0-alpha.1"));
        assert!(parse("3.10.0") > parse("3.9.9"));
        assert_eq!(parse("nightly"), None);
    }

    #[test]
    fn only_newer_releases_of_this_account_count() {
        let release = |tag: &str, page: &str| newer(&json!({"tag_name": tag, "html_url": page}));
        let page = format!("{REPOSITORY}/releases/tag/v99.0.0");
        assert_eq!(release("v99.0.0", &page).unwrap().version, "99.0.0");
        assert!(release("v99.0.0", "https://github.com/najathi/renamed/releases/tag/v99.0.0").is_some());
        assert_eq!(release("v2.1.1", &page), None);
        assert_eq!(release("v99.0.0", "https://github.com/najathi-fake/dropfold/releases"), None);
        assert_eq!(release("v99.0.0", "https://example.com/releases"), None);
    }
}
