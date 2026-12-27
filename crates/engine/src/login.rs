//! Starting the app when the user logs in.

use std::io;
use std::path::Path;

/// Makes the system start `program` in the background at login, or stops it doing so.
#[cfg(target_os = "macos")]
pub fn set(program: &Path, enabled: bool) -> io::Result<()> {
    use crate::about::BUNDLE_ID;
    let agents = crate::paths::home().join("Library/LaunchAgents");
    // Version 2 would otherwise start as well and compete for the same files.
    remove(&agents, "com.najathi.airdropcompress.login")?;
    let label = format!("{BUNDLE_ID}.login");
    if !enabled {
        return remove(&agents, &label);
    }
    let program = program.to_string_lossy().replace('&', "&amp;").replace('<', "&lt;");
    // Restarted after a crash, but not after the user quits.
    let plist = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>Label</key><string>{label}</string>
<key>ProgramArguments</key><array><string>{program}</string><string>--background</string></array>
<key>RunAtLoad</key><true/>
<key>KeepAlive</key><dict><key>SuccessfulExit</key><false/></dict>
<key>ProcessType</key><string>Interactive</string>
<key>AssociatedBundleIdentifiers</key><array><string>{BUNDLE_ID}</string></array>
</dict></plist>
"#
    );
    let file = agents.join(format!("{label}.plist"));
    if std::fs::read_to_string(&file).is_ok_and(|current| current == plist) {
        return Ok(());
    }
    std::fs::create_dir_all(&agents)?;
    std::fs::write(file, plist)
}

#[cfg(target_os = "macos")]
fn remove(agents: &Path, label: &str) -> io::Result<()> {
    let file = agents.join(format!("{label}.plist"));
    if !file.exists() {
        return Ok(());
    }
    std::fs::remove_file(file)?;
    // If this very process was started by the login item, removing it from launchd would end it.
    if std::env::var("XPC_SERVICE_NAME").is_ok_and(|name| name == label) {
        return Ok(());
    }
    // SAFETY: getuid has no preconditions and can't fail.
    let service = format!("gui/{}/{label}", unsafe { libc::getuid() });
    std::process::Command::new("/bin/launchctl").arg("bootout").arg(service).output().map(drop)
}

#[cfg(target_os = "linux")]
pub fn set(program: &Path, enabled: bool) -> io::Result<()> {
    let config = std::env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty());
    let folder = config.map_or_else(|| crate::paths::home().join(".config"), Into::into).join("autostart");
    let file = folder.join("dropfold.desktop");
    if !enabled {
        return if file.exists() { std::fs::remove_file(file) } else { Ok(()) };
    }
    // An AppImage runs from a temporary mount; its real place is in this variable.
    let program = std::env::var_os("APPIMAGE").map_or_else(|| program.to_owned(), Into::into);
    let mut quoted = String::new();
    for c in program.to_string_lossy().chars() {
        if matches!(c, '"' | '`' | '$' | '\\') {
            quoted.push('\\');
        }
        quoted.push(c);
    }
    let quoted = quoted.replace('\\', "\\\\").replace('%', "%%");
    std::fs::create_dir_all(&folder)?;
    std::fs::write(
        file,
        format!("[Desktop Entry]\nType=Application\nName=Dropfold\nExec=\"{quoted}\" --background\nIcon=dropfold\n"),
    )
}

#[cfg(windows)]
pub fn set(program: &Path, enabled: bool) -> io::Result<()> {
    const KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
    let mut command = std::process::Command::new("reg");
    if enabled {
        let value = format!("\"{}\" --background", program.display());
        command.args(["add", KEY, "/v", "Dropfold", "/t", "REG_SZ", "/f", "/d", &value]);
    } else {
        command.args(["delete", KEY, "/v", "Dropfold", "/f"]);
    }
    crate::platform::no_console(&mut command);
    let done = command.output()?.status.success();
    // Deleting an entry that isn't there fails, which is fine.
    if done || !enabled { Ok(()) } else { Err(io::Error::other("the registry refused the change")) }
}
