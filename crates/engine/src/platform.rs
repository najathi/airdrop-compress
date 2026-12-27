//! Small differences between operating systems.

use std::fs::Metadata;
use std::path::Path;
use std::time::SystemTime;

/// Senders whose files are what this app is for. Anything else with a tag was downloaded.
#[cfg(target_os = "macos")]
const AIRDROP_AGENTS: [&str; 3] = ["sharingd", "airdrop", "airdropui"];
#[cfg(target_os = "macos")]
const QUARANTINE: &str = "com.apple.quarantine";

/// The app that downloaded this file, unless it came by AirDrop or that isn't known.
pub fn downloaded_by(path: &Path) -> Option<String> {
    #[cfg(target_os = "macos")]
    {
        let tag = xattr::get(path, QUARANTINE).ok()??;
        let tag = String::from_utf8_lossy(&tag);
        let agent = tag.split(';').nth(2)?.trim();
        (!agent.is_empty() && !AIRDROP_AGENTS.contains(&agent.to_lowercase().as_str())).then(|| agent.to_owned())
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = path;
        None
    }
}

/// Copies the "came from another device" tag, so Gatekeeper still checks what was made from it.
pub fn copy_origin(source: &Path, target: &Path) {
    #[cfg(target_os = "macos")]
    if let Ok(Some(tag)) = xattr::get(source, QUARANTINE)
        && let Err(e) = xattr::set(target, QUARANTINE, &tag)
    {
        log::warn!("Couldn't tag {}: {e}", target.display());
    }
    #[cfg(not(target_os = "macos"))]
    let _ = (source, target);
}

/// When the file landed in its folder. Its modification date can't tell: that is when a photo
/// was taken.
pub fn arrived(metadata: &Metadata) -> Option<SystemTime> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let seconds = u64::try_from(metadata.ctime()).ok()?;
        let nanos = u32::try_from(metadata.ctime_nsec()).ok()?;
        Some(SystemTime::UNIX_EPOCH + std::time::Duration::new(seconds, nanos))
    }
    #[cfg(not(unix))]
    metadata.created().ok()
}

/// Keeps a console window from flashing up on Windows.
pub fn no_console(command: &mut std::process::Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(windows))]
    let _ = command;
}
