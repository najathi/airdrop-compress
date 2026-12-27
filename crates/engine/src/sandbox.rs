//! Limits what a conversion process can do.
//!
//! On macOS the process can read only system files, the app itself and the one received file,
//! write only to its scratch folder, and reach neither the network nor other apps.

use std::path::{Path, PathBuf};
use std::process::Command;

#[cfg(target_os = "macos")]
const SANDBOX_EXEC: &str = "/usr/bin/sandbox-exec";

/// A command that runs `program` with access to `input` and `scratch` only.
pub fn command(program: &Path, input: &Path, scratch: &Path) -> Command {
    // Without the tool this fails to start, rather than running unprotected.
    #[cfg(target_os = "macos")]
    {
        let mut command = Command::new(SANDBOX_EXEC);
        command.arg("-p").arg(profile(program, input, scratch)).arg(program);
        command
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (input, scratch);
        Command::new(program)
    }
}

#[cfg(target_os = "macos")]
fn profile(program: &Path, input: &Path, scratch: &Path) -> String {
    // Sandbox strings escape like JSON.
    let quote = |p: &Path| {
        let real = p.canonicalize().unwrap_or_else(|_| p.to_owned());
        serde_json::Value::from(real.to_string_lossy()).to_string()
    };
    let (program, input, scratch) = (quote(program), quote(input), quote(scratch));
    // The last folder is Rosetta, for the Intel version on Apple silicon.
    format!(
        r#"(version 1)
(deny default)
(allow process-exec (literal {program}))
(allow file-read-metadata)
(allow file-read* (literal "/") (literal {program}) (literal {input}) (subpath {scratch})
    (subpath "/System") (subpath "/usr/lib") (subpath "/usr/share") (subpath "/private/var/db/dyld")
    (subpath "/private/var/db/timezone") (literal "/dev/null") (literal "/dev/random") (literal "/dev/urandom")
    (subpath "/Library/Apple/usr/libexec/oah"))
(allow file-write* (subpath {scratch}))
(allow file-write-data (literal "/dev/null"))
(allow sysctl-read)
"#
    )
}

pub fn available() -> bool {
    cfg!(target_os = "macos") && Path::new("/usr/bin/sandbox-exec").exists()
}

/// A command that runs a plugin in Python (its program and home folder), with access to the
/// received file, the plugin's own folder and a scratch folder.
pub fn plugin(
    python: &(PathBuf, PathBuf),
    input: &Path,
    folder: &Path,
    scratch: &Path,
    network: bool,
    programs: bool,
) -> Command {
    let quote = |p: &Path| {
        let real = p.canonicalize().unwrap_or_else(|_| p.to_owned());
        serde_json::Value::from(real.to_string_lossy()).to_string()
    };
    let (program, home) = (quote(&python.0), quote(&python.1));
    let (input, folder, scratch) = (quote(input), quote(folder), quote(scratch));
    // Only what logging needs; with network access also what names and certificates need.
    let mut services = vec!["system.logger", "logd", "diagnosticd", "system.notification_center"];
    services.push("system.opendirectoryd.libinfo");
    if network {
        services.extend(["dnssd.service", "trustd", "trustd.agent", "networkd", "nehelper"]);
        services.extend(["SystemConfiguration.configd", "SystemConfiguration.DNSConfiguration"]);
    }
    let services: String = services.iter().map(|s| format!("(global-name \"com.apple.{s}\")")).collect();
    let network = if network { "" } else { "(deny network*)" };
    let programs = if programs {
        String::new()
    } else {
        // Python's own launcher starts the real program inside its home folder.
        format!("(deny process-exec*)(allow process-exec* (literal {program}) (subpath {home}))")
    };
    let profile = format!(
        r#"(version 1)
(allow default)
(deny file-read*)
(allow file-read-metadata)
(allow file-read* (literal "/") (subpath "/System") (subpath "/usr") (subpath "/bin") (subpath "/sbin")
    (subpath "/dev") (subpath "/private/etc") (subpath "/private/var/db/timezone") (subpath "/private/var/db/dyld")
    (subpath "/Library/Preferences/Logging") (subpath "/Library/Apple/usr/libexec/oah") (subpath {home}) (subpath {folder}) (literal {input}) (subpath {scratch}))
(deny file-write*)
(allow file-write* (subpath {scratch}) (literal "/dev/null") (literal "/dev/dtracehelper"))
(deny mach-lookup)
(allow mach-lookup {services})
(deny appleevent-send)
{network}
{programs}
"#
    );
    let mut command = Command::new("/usr/bin/sandbox-exec");
    command.arg("-p").arg(profile).arg(&python.0);
    command
}
