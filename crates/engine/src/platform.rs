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

/// Marks a file from another device, so Gatekeeper checks it like one that came by AirDrop.
pub fn mark_received(file: &Path) {
    #[cfg(target_os = "macos")]
    {
        let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        if let Err(e) = xattr::set(file, QUARANTINE, format!("0081;{now:x};Dropfold;").as_bytes()) {
            log::warn!("Couldn't tag {}: {e}", file.display());
        }
    }
    #[cfg(not(target_os = "macos"))]
    let _ = file;
}

/// What the owner calls this computer.
pub fn computer_name() -> String {
    #[cfg(target_os = "macos")]
    let name = std::process::Command::new("/usr/sbin/scutil")
        .args(["--get", "ComputerName"])
        .output()
        .map(|out| String::from_utf8_lossy(&out.stdout).into_owned());
    #[cfg(target_os = "linux")]
    let name = std::fs::read_to_string("/proc/sys/kernel/hostname");
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    let name = std::env::var("COMPUTERNAME");
    name.map(|n| n.trim().to_owned()).ok().filter(|n| !n.is_empty()).unwrap_or_else(|| "Computer".into())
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

/// How long ago the file last changed, where the system records that reliably. Windows only
/// knows when it was created, which says nothing about a copy that is still running.
pub fn unchanged_for(metadata: &Metadata) -> Option<std::time::Duration> {
    if cfg!(unix) { arrived(metadata)?.elapsed().ok() } else { None }
}

/// Whether another program still has the file open for writing. Windows gives a file its full
/// size before copying starts, so its size alone can't tell.
pub fn being_written(path: &Path) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_SHARE_READ: u32 = 1;
        const ERROR_SHARING_VIOLATION: i32 = 32;
        let opened = std::fs::File::options().read(true).share_mode(FILE_SHARE_READ).open(path);
        opened.is_err_and(|e| e.raw_os_error() == Some(ERROR_SHARING_VIOLATION))
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        false
    }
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
