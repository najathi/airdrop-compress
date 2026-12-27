//! Limits what a conversion process can do.
//!
//! On macOS the process can read only system files, the app itself and the one received file,
//! write only to its scratch folder, and reach neither the network nor other apps.

use std::path::Path;
use std::process::Command;

#[cfg(target_os = "macos")]
const SANDBOX_EXEC: &str = "/usr/bin/sandbox-exec";

/// A command that runs `program` with access to `input` and `scratch` only.
pub fn command(program: &Path, input: &Path, scratch: &Path) -> Command {
    #[cfg(target_os = "macos")]
    if Path::new(SANDBOX_EXEC).exists() {
        let mut command = Command::new(SANDBOX_EXEC);
        command.arg("-p").arg(profile(program, input, scratch)).arg(program);
        return command;
    }
    let _ = (input, scratch);
    Command::new(program)
}

#[cfg(target_os = "macos")]
fn profile(program: &Path, input: &Path, scratch: &Path) -> String {
    // Sandbox strings escape like JSON.
    let quote = |p: &Path| {
        let real = p.canonicalize().unwrap_or_else(|_| p.to_owned());
        serde_json::Value::from(real.to_string_lossy()).to_string()
    };
    let (program, input, scratch) = (quote(program), quote(input), quote(scratch));
    format!(
        r#"(version 1)
(deny default)
(allow process-exec (literal {program}))
(allow file-read-metadata)
(allow file-read* (literal "/") (literal {program}) (literal {input}) (subpath {scratch})
    (subpath "/System") (subpath "/usr/lib") (subpath "/usr/share") (subpath "/private/var/db/dyld")
    (subpath "/private/var/db/timezone") (literal "/dev/null") (literal "/dev/random") (literal "/dev/urandom"))
(allow file-write* (subpath {scratch}))
(allow file-write-data (literal "/dev/null"))
(allow sysctl-read)
"#
    )
}
