//! Converts one file in a separate, restricted process.
//!
//! Received files can come from anyone nearby. A file that crashes or misleads a decoder can
//! then neither stop the app nor reach the user's data, and all memory is returned at once.

use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use dropfold_core::documents::{self, DocumentError};
use dropfold_core::images::{self, ImageError};
use dropfold_core::settings::Settings;
use serde::{Deserialize, Serialize};

use crate::sandbox;

/// First argument that starts the app as a worker.
pub const FLAG: &str = "--convert-one";
const TIMEOUT: Duration = Duration::from_secs(300);
/// Far above any photo; a file is read into memory whole.
const MAX_IMAGE_BYTES: u64 = 1 << 30;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Image,
    Document,
}

impl Kind {
    /// What converts files with this lower-case extension, if anything does.
    pub fn of(extension: &str, settings: &Settings) -> Option<Self> {
        if images::EXTENSIONS.contains(&extension) {
            return settings.images.enabled.then_some(Self::Image);
        }
        let known = documents::MARKDOWN_EXTENSIONS.contains(&extension)
            || documents::code_language(extension).is_some()
            || (cfg!(target_os = "macos") && documents::LEGACY_EXTENSIONS.contains(&extension));
        (known && settings.documents.enabled).then_some(Self::Document)
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::Image => "image",
            Self::Document => "document",
        }
    }

    pub fn processor(self) -> &'static str {
        match self {
            Self::Image => "Image converter",
            Self::Document => "Document converter",
        }
    }
}

#[derive(Serialize, Deserialize)]
struct Request {
    kind: Kind,
    input: PathBuf,
    /// The received file's name. `input` differs when the system converted it first.
    name: String,
    folder: PathBuf,
    settings: Settings,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Made {
    pub path: PathBuf,
    /// Appended to the file's stem, such as `.webp` or `-800w.webp`.
    pub suffix: String,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Response {
    Done { made: Vec<Made>, note: String },
    Skipped(String),
    Failed(String),
}

#[derive(Debug)]
pub struct Conversion {
    pub made: Vec<Made>,
    pub note: String,
}

#[derive(Debug, thiserror::Error)]
pub enum ConvertError {
    #[error("{0}")]
    Skip(String),
    #[error("{0}")]
    Failed(String),
    #[error("Couldn't run the converter: {0}")]
    Io(#[from] io::Error),
}

pub fn extension(path: &Path) -> String {
    path.extension().map_or(String::new(), |e| e.to_string_lossy().to_lowercase())
}

/// Converts `source`, writing results to `scratch`. `program` is this app.
pub fn convert(
    program: &Path,
    kind: Kind,
    source: &Path,
    scratch: &Path,
    settings: &Settings,
) -> Result<Conversion, ConvertError> {
    let extension = extension(source);
    let mut input = source.to_owned();
    let size = fs::metadata(source)?.len();
    if kind == Kind::Image && size > MAX_IMAGE_BYTES {
        return Err(ConvertError::Skip("Larger than 1 GB".into()));
    }
    if kind == Kind::Document {
        let limit = u64::from(settings.documents.max_size_mb);
        if size > limit << 20 {
            return Err(ConvertError::Skip(format!("Larger than {limit} MB")));
        }
        if documents::LEGACY_EXTENSIONS.contains(&extension.as_str()) {
            input = legacy_to_html(source, scratch)?;
        }
    }
    let name = source.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let request = Request { kind, input, name, folder: scratch.to_owned(), settings: settings.clone() };
    let answer = ask(program, &request.input, &request)?;
    let Some(output) = answer else {
        return Err(ConvertError::Failed("Took longer than 5 minutes to convert and was stopped".into()));
    };
    match serde_json::from_slice(&output) {
        Ok(Response::Done { made, note }) => {
            // Trust only regular files the worker put in its own folder.
            let genuine = |m: &Made| {
                m.path.parent() == Some(scratch) && fs::symlink_metadata(&m.path).is_ok_and(|f| f.is_file())
            };
            if made.is_empty() || !made.iter().all(genuine) {
                return Err(ConvertError::Failed("The converter returned an unexpected result".into()));
            }
            Ok(Conversion { made, note })
        }
        Ok(Response::Skipped(reason)) => Err(ConvertError::Skip(reason)),
        Ok(Response::Failed(reason)) => Err(ConvertError::Failed(reason)),
        Err(_) => Err(ConvertError::Failed("The converter stopped - the file may be damaged".into())),
    }
}

/// Starts a worker that may read only `granted`, and returns its answer.
fn ask(program: &Path, granted: &Path, request: &Request) -> io::Result<Option<Vec<u8>>> {
    let mut command = sandbox::command(program, granted, &request.folder);
    command.arg(FLAG).env_clear().env("TMPDIR", &request.folder).current_dir(&request.folder);
    #[cfg(windows)] // programs can't start without it
    command.env("SystemRoot", std::env::var_os("SystemRoot").unwrap_or_default());
    run(command, &serde_json::to_vec(request)?, TIMEOUT, Stdio::null())
}

/// For tests: asks a worker that may read only `granted` to read `input`.
#[doc(hidden)]
pub fn probe(
    program: &Path,
    granted: &Path,
    input: &Path,
    scratch: &Path,
    settings: &Settings,
) -> Result<(), String> {
    let request = Request {
        kind: Kind::Document,
        input: input.canonicalize().map_err(|e| e.to_string())?,
        name: input.file_name().unwrap_or_default().to_string_lossy().into_owned(),
        folder: scratch.canonicalize().map_err(|e| e.to_string())?,
        settings: settings.clone(),
    };
    let answer = ask(program, granted, &request).map_err(|e| e.to_string())?.ok_or("timed out")?;
    match serde_json::from_slice(&answer).map_err(|e| e.to_string())? {
        Response::Done { .. } => Ok(()),
        Response::Skipped(reason) | Response::Failed(reason) => Err(reason),
    }
}

/// Older formats become HTML with macOS's own converter, in the same sandbox as everything else.
/// `-noload` stops it from fetching what a document links to.
fn legacy_to_html(source: &Path, scratch: &Path) -> Result<PathBuf, ConvertError> {
    if let Ok(file) = fs::File::open(source) {
        documents::check_archive(&extension(source), file).map_err(document_error)?;
    }
    let html = scratch.join("legacy.html");
    let mut command = sandbox::command(Path::new("/usr/bin/textutil"), source, scratch);
    command.args(["-noload", "-convert", "html", "-output"]).arg(&html).arg(source).current_dir(scratch);
    let finished = run(command, &[], Duration::from_secs(120), Stdio::null())?;
    if finished.is_none() || !html.is_file() {
        return Err(ConvertError::Failed("macOS couldn't read this document - it may be damaged".into()));
    }
    Ok(html)
}

/// Runs a command to the end and returns what it printed, or `None` if it took too long.
pub(crate) fn run(
    mut command: Command,
    input: &[u8],
    timeout: Duration,
    errors: Stdio,
) -> io::Result<Option<Vec<u8>>> {
    crate::platform::no_console(&mut command);
    let mut child = command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(errors).spawn()?;
    if let Some(mut stdin) = child.stdin.take() {
        // A worker that already stopped is reported through its missing answer.
        let _ = stdin.write_all(input);
    }
    let mut stdout = child.stdout.take().ok_or_else(|| io::Error::other("no output pipe"))?;
    let (send, answer) = mpsc::channel();
    std::thread::spawn(move || {
        let mut out = Vec::new();
        // The answer is small; never let a hostile worker fill the memory.
        let result = stdout.by_ref().take(1 << 20).read_to_end(&mut out).map(|_| out);
        // Nobody listens any more if the worker took too long.
        let _ = send.send(result);
    });
    let deadline = Instant::now() + timeout;
    let mut pause = Duration::from_millis(2);
    loop {
        if child.try_wait()?.is_some() {
            break;
        }
        if Instant::now() > deadline {
            child.kill()?;
            child.wait()?;
            return Ok(None);
        }
        std::thread::sleep(pause);
        pause = (pause * 2).min(Duration::from_millis(50));
    }
    // A program that a plugin left running may hold the pipe open for ever.
    answer.recv_timeout(Duration::from_secs(5)).map_err(io::Error::other)?.map(Some)
}

fn document_error(e: DocumentError) -> ConvertError {
    match e {
        DocumentError::Skip(reason) => ConvertError::Skip(reason),
        DocumentError::Unreadable => ConvertError::Failed(e.to_string()),
    }
}

/// The worker process: reads one request, answers, ends.
pub fn main() -> io::Result<()> {
    let request: Request = serde_json::from_reader(io::stdin().lock())?;
    let response = match work(&request) {
        Ok(Conversion { made, note }) => Response::Done { made, note },
        Err(ConvertError::Skip(reason)) => Response::Skipped(reason),
        Err(e) => Response::Failed(e.to_string()),
    };
    serde_json::to_writer(io::stdout().lock(), &response)?;
    Ok(())
}

fn work(request: &Request) -> Result<Conversion, ConvertError> {
    let extension = extension(&request.input);
    if request.kind == Kind::Document {
        documents::check_archive(&extension, fs::File::open(&request.input)?).map_err(document_error)?;
    }
    let data = fs::read(&request.input)?;
    let (outputs, note) = match request.kind {
        Kind::Image => {
            let done = images::convert(&data, &extension, &request.settings.images).map_err(|e| match e {
                ImageError::Skip(reason) => ConvertError::Skip(reason),
                e => ConvertError::Failed(e.to_string()),
            })?;
            (done.outputs.into_iter().map(|o| (o.data, o.suffix)).collect(), done.note)
        }
        Kind::Document => {
            let converted_first = request.input.file_name().is_some_and(|n| *n != *request.name);
            let name = if converted_first { "legacy.html" } else { &request.name };
            let text = documents::to_markdown(&data, name).map_err(document_error)?;
            (vec![(text.into_bytes(), ".md".to_owned())], String::new())
        }
    };
    let mut made = Vec::new();
    for (index, (data, suffix)) in outputs.into_iter().enumerate() {
        let path = request.folder.join(format!("out{index}"));
        fs::write(&path, data)?;
        made.push(Made { path, suffix });
    }
    Ok(Conversion { made, note })
}
