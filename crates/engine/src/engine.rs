//! The watcher: notices files arriving in the watched folder and converts each one.

use std::collections::{HashMap, HashSet, VecDeque};
use std::fs::{self, File};
use std::io::{self, Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, PoisonError, Weak};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime};

use dropfold_core::activity::{Activity, Status};
use dropfold_core::history::{self, History};
use dropfold_core::naming::{fit_name, human_size, seo_slug};
use dropfold_core::settings::{Format, Settings};
use dropfold_sync::{Devices, Reach};
use notify::Watcher;
use serde_json::{Value, json};

use crate::paths::{self, Paths};
use crate::platform;
use crate::plugins::{Plugin, Plugins};
use crate::settings_file::{SaveError, SettingsFile};
use crate::worker::{self, ConvertError, Kind, extension};

/// Safety net for file events the system didn't deliver.
const RESCAN: Duration = Duration::from_secs(30);
/// A batch is reported once no file has finished for this long.
const BATCH_QUIET: Duration = Duration::from_secs(4);
/// Version 1's output folder, renamed at the first start.
const VERSION_1_OUTPUT: &str = "Image Compressed";
const UNFINISHED: [&str; 4] = ["download", "crdownload", "part", "tmp"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    Stopped,
    Starting,
    Running,
    Paused,
    /// The system blocks access to the watched folder.
    NeedsAccess(PathBuf),
    /// Another copy of the app is converting files.
    Locked,
    Error(String),
}

impl State {
    pub fn describe(&self) -> String {
        match self {
            Self::Stopped => "Stopped".into(),
            Self::Starting => "Starting…".into(),
            Self::Running => "Watching for new files".into(),
            Self::Paused => "Paused".into(),
            Self::NeedsAccess(folder) => format!("Needs permission to read {}", folder.display()),
            Self::Locked => "Another copy is already converting files".into(),
            Self::Error(message) => message.clone(),
        }
    }
}

type Listener = Box<dyn Fn() + Send + Sync>;
type Reporter = Box<dyn Fn(&str) + Send + Sync>;

pub struct Engine {
    pub activity: Activity,
    pub history: History,
    pub paths: Paths,
    pub plugins: Plugins,
    pub(crate) settings: SettingsFile,
    pub(crate) devices: OnceLock<Arc<Devices>>,
    pub(crate) opening_devices: Mutex<()>,
    /// Held while names are chosen in the results folder and files moved to them.
    pub(crate) placing: Mutex<()>,
    /// This app, started again for each conversion.
    program: PathBuf,
    launched: SystemTime,
    state: Mutex<State>,
    session: Mutex<Option<Running>>,
    started_before: Mutex<bool>,
    left: Mutex<Option<Left>>,
    changed: OnceLock<Listener>,
    report: OnceLock<Reporter>,
    pub(crate) this: Weak<Self>,
}

struct Running {
    session: Arc<Session>,
    thread: JoinHandle<()>,
}

pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Default, Clone, Copy)]
struct Batch {
    images: u64,
    documents: u64,
    plugins: u64,
    before: u64,
    after: u64,
    failed: u64,
}

impl Batch {
    fn describe(&self) -> Option<String> {
        let plural = |n: u64| if n == 1 { "" } else { "s" };
        let mut parts = Vec::new();
        if self.images > 0 {
            let (before, after) = (human_size(self.before), human_size(self.after));
            let saved = 100.0 - self.after as f64 / self.before.max(1) as f64 * 100.0;
            let change = if saved >= 0.0 { format!("{saved:.0}% smaller") } else { format!("{:.0}% larger", -saved) };
            parts.push(format!("{} image{}: {before} → {after} ({change})", self.images, plural(self.images)));
        }
        if self.documents > 0 {
            parts.push(format!("{} document{} converted to Markdown", self.documents, plural(self.documents)));
        }
        if self.plugins > 0 {
            parts.push(format!("{} file{} converted by plugins", self.plugins, plural(self.plugins)));
        }
        if self.failed > 0 {
            parts.push(format!("{} failed", self.failed));
        }
        (!parts.is_empty()).then(|| parts.join(". "))
    }
}

struct Job {
    path: PathBuf,
    /// Chosen by the user: convert it wherever it came from, even again.
    chosen: bool,
}

/// What a session leaves for the next one, so a changed setting or a pause loses no files.
struct Left {
    watch: PathBuf,
    work: Work,
    /// Only a setting changed, so files that arrive in between are new. After a pause they aren't.
    seamless: bool,
}

#[derive(Default)]
struct Work {
    /// The files that were already here are known.
    ready: bool,
    queue: VecDeque<Job>,
    /// Queued or being converted.
    pending: HashSet<PathBuf>,
    /// Size and date of files already handled.
    seen: HashMap<PathBuf, (u64, Option<SystemTime>)>,
    /// Files that were here before the app started; left alone.
    old: HashMap<PathBuf, file_id::FileId>,
    /// Names already reported as unsupported.
    unsupported: HashSet<PathBuf>,
    batch: Batch,
    batch_changed: Option<Instant>,
}

#[derive(Default)]
struct Signal {
    stop: bool,
    /// A file was finished, so the watching thread has a batch to follow.
    finished: bool,
}

/// One stretch of watching, from start to pause or quit.
struct Session {
    watch: PathBuf,
    output: PathBuf,
    work: Mutex<Work>,
    wake: Condvar,
    signal: Mutex<Signal>,
    signalled: Condvar,
}

impl Session {
    fn is_stopping(&self) -> bool {
        lock(&self.signal).stop
    }

    /// Waits, and returns true as soon as the session should end.
    fn wait(&self, time: Duration) -> bool {
        let signal = lock(&self.signal);
        self.signalled.wait_timeout_while(signal, time, |s| !s.stop).unwrap_or_else(PoisonError::into_inner).0.stop
    }

    /// Like [`Self::wait`], but also returns early, with false, when a file was finished.
    fn wait_for_file(&self, time: Duration) -> bool {
        let signal = lock(&self.signal);
        let waiting = |s: &mut Signal| !s.stop && !s.finished;
        let mut signal =
            self.signalled.wait_timeout_while(signal, time, waiting).unwrap_or_else(PoisonError::into_inner).0;
        signal.finished = false;
        signal.stop
    }

    fn end(&self) {
        lock(&self.signal).stop = true;
        self.signalled.notify_all();
        // Taking the lock first means no worker can miss this between its check and its wait.
        drop(lock(&self.work));
        self.wake.notify_all();
    }

    fn enqueue(&self, path: &Path, chosen: bool) -> bool {
        let mut work = lock(&self.work);
        if !work.pending.insert(path.to_owned()) {
            return false;
        }
        work.queue.push_back(Job { path: path.to_owned(), chosen });
        self.wake.notify_one();
        true
    }

    fn is_relevant(&self, path: &Path) -> bool {
        let hidden = path.file_name().is_none_or(|n| n.to_string_lossy().starts_with('.'));
        !hidden && path.parent() == Some(&self.watch) && !UNFINISHED.contains(&extension(path).as_str())
    }
}

/// What converts a file.
enum Converter {
    BuiltIn(Kind),
    Plugin(Arc<Plugin>),
}

impl Converter {
    fn kind(&self) -> &'static str {
        match self {
            Self::BuiltIn(kind) => kind.id(),
            Self::Plugin(_) => "plugin",
        }
    }

    fn name(&self) -> &str {
        match self {
            Self::BuiltIn(kind) => kind.processor(),
            Self::Plugin(plugin) => plugin.manifest.as_ref().map_or("Plugin", |m| &m.name),
        }
    }
}

enum Ready {
    Yes(fs::Metadata),
    Gone,
    Empty,
    NeverFinished,
    Stopped,
}

impl Engine {
    pub fn new(paths: Paths, program: PathBuf) -> Arc<Self> {
        Arc::new_cyclic(|this| Self {
            activity: Activity::load(paths.activity()),
            history: History::new(paths.history()),
            settings: SettingsFile::open(paths.settings()),
            plugins: Plugins::new(paths.plugins()),
            devices: OnceLock::new(),
            opening_devices: Mutex::default(),
            placing: Mutex::default(),
            paths,
            program,
            launched: SystemTime::now(),
            state: Mutex::new(State::Stopped),
            session: Mutex::default(),
            started_before: Mutex::new(false),
            left: Mutex::default(),
            changed: OnceLock::new(),
            report: OnceLock::new(),
            this: this.clone(),
        })
    }

    /// Called from any thread whenever something shown to the user changes.
    pub fn on_change(&self, listener: impl Fn() + Send + Sync + 'static) {
        let _ = self.changed.set(Box::new(listener));
    }

    /// Called with a summary after each batch of files.
    pub fn on_batch(&self, reporter: impl Fn(&str) + Send + Sync + 'static) {
        let _ = self.report.set(Box::new(reporter));
    }

    pub(crate) fn notify_change(&self) {
        if let Some(listener) = self.changed.get() {
            listener();
        }
    }

    pub fn settings(&self) -> Settings {
        self.settings.current()
    }

    pub fn state(&self) -> State {
        lock(&self.state).clone()
    }

    fn set_state(&self, state: State) {
        let mut current = lock(&self.state);
        if *current != state {
            log::info!("{}", state.describe());
            *current = state;
            drop(current);
            self.notify_change();
        }
    }

    pub fn watch_folder(&self) -> PathBuf {
        paths::watch_folder(&self.settings())
    }

    pub fn output_folder(&self) -> PathBuf {
        let settings = self.settings();
        paths::output_folder(&settings, &paths::watch_folder(&settings))
    }

    // Control -------------------------------------------------------------

    /// Connects to the other devices, and starts watching unless the user paused it.
    pub fn start(&self) {
        self.start_devices();
        if self.settings().general.paused {
            self.set_state(State::Paused);
            return;
        }
        let mut slot = lock(&self.session);
        if slot.as_ref().is_some_and(|r| !r.thread.is_finished()) {
            return;
        }
        if let Some(ended) = slot.take() {
            self.keep(&ended.session, false);
        }
        let Some(engine) = self.this.upgrade() else { return };
        let session = Arc::new(self.new_session());
        let for_thread = session.clone();
        self.set_state(State::Starting);
        let since = self.new_since();
        let thread = thread::spawn(move || engine.watch(&for_thread, since));
        *slot = Some(Running { session, thread });
    }

    fn start_devices(&self) {
        if let Some(devices) = self.open_devices(Reach::Network) {
            devices.start();
        }
    }

    /// Stops watching and waits for conversions in progress.
    pub fn stop(&self) {
        self.end_session(false);
        if let Some(devices) = self.devices() {
            devices.stop();
        }
    }

    fn end_session(&self, seamless: bool) {
        let running = lock(&self.session).take();
        if let Some(Running { session, thread }) = running {
            session.end();
            if thread.join().is_err() {
                log::error!("The watcher stopped unexpectedly");
            }
            self.keep(&session, seamless);
        }
        let paused = self.settings().general.paused;
        self.set_state(if paused { State::Paused } else { State::Stopped });
    }

    fn keep(&self, session: &Session, seamless: bool) {
        let mut work = std::mem::take(&mut *lock(&session.work));
        let mut left = lock(&self.left);
        if work.ready {
            *left = Some(Left { watch: session.watch.clone(), work, seamless });
        } else if !work.queue.is_empty() {
            // It never got as far as watching, so only files the user chose are waiting.
            let new = || Left { watch: session.watch.clone(), work: Work::default(), seamless: false };
            left.get_or_insert_with(new).work.queue.append(&mut work.queue);
        }
    }

    /// Continues where the previous session ended.
    fn take_over(&self, session: &Session, since: SystemTime) {
        let left = lock(&self.left).take();
        let (same, seamless) = left
            .as_ref()
            .map_or((false, false), |l| (l.watch == session.watch, l.watch == session.watch && l.seamless));
        let before = if seamless { HashMap::new() } else { files_before(&session.watch, since) };
        let queue = {
            let mut work = lock(&session.work);
            work.ready = true;
            work.old = before;
            let Some(mut left) = left else { return };
            if seamless {
                work.old = std::mem::take(&mut left.work.old);
                work.seen = std::mem::take(&mut left.work.seen);
                work.unsupported = std::mem::take(&mut left.work.unsupported);
            }
            left.work.queue
        };
        for job in queue.into_iter().filter(|j| same || j.chosen) {
            lock(&session.work).old.remove(&job.path);
            session.enqueue(&job.path, job.chosen);
        }
    }

    pub fn set_paused(&self, paused: bool) -> Result<(), SaveError> {
        self.update_settings(&json!({"general": {"paused": paused}}))
    }

    /// Saves a partial update and applies it.
    pub fn update_settings(&self, patch: &Value) -> Result<(), SaveError> {
        let (old, new) = self.settings.update(patch)?;
        self.share_settings(&old, &new);
        self.apply(&old, &new);
        Ok(())
    }

    pub(crate) fn apply(&self, old: &Settings, new: &Settings) {
        let (a, b) = (&old.general, &new.general);
        let folders =
            |g: &dropfold_core::settings::General| (g.watch_folder.clone(), g.output_folder.clone(), g.workers);
        let running = lock(&self.session).is_some();
        if a.paused != b.paused || (running && folders(a) != folders(b)) {
            self.end_session(!b.paused && !a.paused);
            self.start();
        }
        self.notify_change();
    }

    /// Turns a plugin on, approving its files and permissions as they are now, or off.
    pub fn set_plugin(&self, plugin: &Plugin, on: bool) -> Result<(), String> {
        let id = &plugin.manifest.as_ref().map_err(Clone::clone)?.id;
        let settings = self.settings();
        let state = if on {
            plugin.approval(&settings)?
        } else {
            let mut state = settings.plugins.get(id).cloned().unwrap_or_else(|| json!({}));
            state["enabled"] = false.into();
            state
        };
        self.save_plugin(id, Some(state))
    }

    /// Changes one of a plugin's own settings.
    pub fn set_plugin_value(&self, plugin: &Plugin, key: &str, value: Value) -> Result<(), String> {
        let manifest = plugin.manifest.as_ref().map_err(Clone::clone)?;
        let setting = manifest.settings.iter().find(|s| s.key == key).ok_or("Unknown setting")?;
        if !setting.accepts(&value) {
            return Err(format!("Invalid value for {}", setting.label));
        }
        let settings = self.settings();
        let mut values = plugin.values(&settings);
        values.insert(key.to_owned(), value);
        let mut state = settings.plugins.get(&manifest.id).cloned().unwrap_or_else(|| json!({}));
        state["settings"] = values.into();
        self.save_plugin(&manifest.id, Some(state))
    }

    pub fn remove_plugin(&self, plugin: &Plugin) -> Result<(), String> {
        self.plugins.remove(plugin).map_err(|e| e.to_string())?;
        match &plugin.manifest {
            Ok(manifest) => self.save_plugin(&manifest.id, None),
            Err(_) => Ok(()),
        }
    }

    fn save_plugin(&self, id: &str, state: Option<Value>) -> Result<(), String> {
        self.settings.set_plugin(id, state).map_err(|e| e.to_string())?;
        self.notify_change();
        Ok(())
    }

    /// Plugins that are on get first pick of their file types.
    fn converter(&self, path: &Path, settings: &Settings) -> Option<Converter> {
        let extension = extension(path);
        let plugin = self.plugins.for_extension(&extension, settings).map(Converter::Plugin);
        plugin.or_else(|| Kind::of(&extension, settings).map(Converter::BuiltIn))
    }

    /// Converts files the user picked, wherever they are. Returns how many can be converted.
    pub fn convert(&self, files: &[PathBuf]) -> usize {
        let slot = lock(&self.session);
        let Some(running) = slot.as_ref() else { return 0 };
        let settings = self.settings();
        let supported = files.iter().filter(|f| f.is_file() && self.converter(f, &settings).is_some());
        supported.filter(|f| running.session.enqueue(f, true)).count()
    }

    /// Queues what is already in the watched folder; files converted before are still skipped.
    pub fn convert_existing(&self) -> usize {
        let slot = lock(&self.session);
        slot.as_ref().map_or(0, |running| self.enqueue_existing(&running.session))
    }

    /// How big an image would be in each format with the current settings. Keeps nothing.
    pub fn compare(&self, file: &Path) -> Result<Vec<(Format, u64)>, String> {
        let mut settings = self.settings();
        let images = &mut settings.images;
        (images.jpeg_fallback, images.skip_if_larger, images.responsive_widths) = (false, false, Vec::new());
        let mut sizes = Vec::new();
        for format in [Format::Webp, Format::Avif, Format::Jpeg] {
            settings.images.format = format;
            let scratch = tempfile::tempdir().map_err(|e| e.to_string())?;
            let folder = scratch.path().canonicalize().map_err(|e| e.to_string())?;
            let done =
                worker::convert(&self.program, Kind::Image, file, &folder, &settings).map_err(|e| e.to_string())?;
            sizes.push((format, fs::metadata(&done.made[0].path).map_err(|e| e.to_string())?.len()));
        }
        Ok(sizes)
    }

    fn enqueue_existing(&self, session: &Session) -> usize {
        let settings = self.settings();
        let Ok(entries) = fs::read_dir(&session.watch) else { return 0 };
        entries
            .flatten()
            .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
            .map(|e| e.path())
            .filter(|p| session.is_relevant(p) && self.converter(p, &settings).is_some())
            .filter(|p| {
                let mut work = lock(&session.work);
                work.old.remove(p);
                work.seen.remove(p);
                drop(work);
                session.enqueue(p, false)
            })
            .count()
    }

    /// Converts the files already in the folder, then returns. For the command line.
    pub fn scan(&self) -> Result<(), String> {
        let session = Arc::new(self.new_session());
        let _lock = self.claim_engine().map_err(|e| e.to_string())?.ok_or_else(|| State::Locked.describe())?;
        self.prepare_output(&session)?;
        // Results wait there until the app itself runs again.
        self.open_devices(Reach::Network);
        let count = self.enqueue_existing(&session);
        log::info!("Converting {count} files in {}", session.watch.display());
        self.with_workers(&session, || {
            while !lock(&session.work).pending.is_empty() && !session.wait(Duration::from_millis(20)) {}
            session.end();
        });
        self.report_batch(&session);
        Ok(())
    }

    // Watching ------------------------------------------------------------

    fn new_session(&self) -> Session {
        let settings = self.settings();
        let watch = paths::watch_folder(&settings);
        // File events carry real paths, without links.
        let watch = watch.canonicalize().unwrap_or(watch);
        Session {
            output: paths::output_folder(&settings, &watch),
            watch,
            work: Mutex::default(),
            wake: Condvar::new(),
            signal: Mutex::default(),
            signalled: Condvar::new(),
        }
    }

    /// At first, whatever arrived since the app was launched is new. After a pause, only what
    /// arrives from now on is.
    fn new_since(&self) -> SystemTime {
        let mut before = lock(&self.started_before);
        if std::mem::replace(&mut *before, true) { SystemTime::now() } else { self.launched - Duration::from_secs(2) }
    }

    /// Only one app may convert files at a time. `None` means another one is.
    fn claim_engine(&self) -> io::Result<Option<File>> {
        self.paths.create()?;
        let path = self.paths.engine_lock();
        let mut file = File::options().read(true).write(true).create(true).truncate(false).open(path)?;
        match file.try_lock() {
            Ok(()) => {}
            Err(fs::TryLockError::WouldBlock) => return Ok(None),
            Err(fs::TryLockError::Error(e)) => return Err(e),
        }
        file.set_len(0)?;
        file.rewind()?;
        write!(file, "{}", std::process::id())?;
        Ok(Some(file))
    }

    fn watch(&self, session: &Arc<Session>, since: SystemTime) {
        if let Err(message) = self.try_watch(session, since) {
            log::error!("{message}");
            self.set_state(State::Error(message));
        }
        self.report_batch(session);
    }

    fn try_watch(&self, session: &Arc<Session>, since: SystemTime) -> Result<(), String> {
        let _lock = loop {
            if let Some(lock) = self.claim_engine().map_err(|e| format!("Couldn't open the app's folder: {e}"))? {
                break lock;
            }
            self.set_state(State::Locked);
            if session.wait(Duration::from_secs(5)) {
                return Ok(());
            }
        };
        if !self.wait_for_access(session)? {
            return Ok(());
        }
        // Another copy may have converted files in the meantime, and looked after the devices.
        self.activity.reload();
        self.start_devices();
        self.take_over(session, since);
        self.prepare_output(session)?;

        let (engine, for_events) = (self.this.clone(), Arc::downgrade(session));
        let mut watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
            let (Some(engine), Some(session)) = (engine.upgrade(), for_events.upgrade()) else { return };
            match event {
                Ok(event) => event.paths.iter().for_each(|p| engine.notice(&session, p)),
                Err(e) => log::warn!("File events: {e}"),
            }
        })
        .map_err(|e| e.to_string())?;
        watcher
            .watch(&session.watch, notify::RecursiveMode::NonRecursive)
            .map_err(|e| format!("Couldn't watch {}: {e}", session.watch.display()))?;
        self.set_state(State::Running);

        self.with_workers(session, || {
            let mut scanned: Option<Instant> = None;
            loop {
                if scanned.is_none_or(|t| t.elapsed() >= RESCAN) {
                    self.rescan(session);
                    scanned = Some(Instant::now());
                }
                let batch = lock(&session.work).batch_changed;
                if batch.is_some_and(|t| t.elapsed() >= BATCH_QUIET) {
                    self.report_batch(session);
                }
                // Sleep for the whole period when idle; wake often only while a batch is open.
                let pause = if batch.is_some() { Duration::from_secs(1) } else { RESCAN };
                if session.wait_for_file(pause) {
                    break;
                }
                self.pick_up_settings();
            }
        });
        Ok(())
    }

    /// Applies settings another process saved.
    fn pick_up_settings(&self) {
        if let Some((old, new)) = self.settings.reload()
            && let Some(engine) = self.this.upgrade()
        {
            // On its own thread: applying may stop the session this one belongs to.
            thread::spawn(move || {
                engine.share_settings(&old, &new);
                engine.apply(&old, &new);
            });
        }
    }

    fn wait_for_access(&self, session: &Session) -> Result<bool, String> {
        loop {
            match fs::read_dir(&session.watch) {
                Ok(_) => return Ok(true),
                Err(e) if e.kind() == io::ErrorKind::PermissionDenied => {
                    self.set_state(State::NeedsAccess(session.watch.clone()));
                    if session.wait(Duration::from_secs(10)) {
                        return Ok(false);
                    }
                }
                Err(e) if e.kind() == io::ErrorKind::NotFound => {
                    return Err(format!("The folder {} doesn't exist. Choose another one.", session.watch.display()));
                }
                Err(e) => return Err(format!("Couldn't read {}: {e}", session.watch.display())),
            }
        }
    }

    fn prepare_output(&self, session: &Session) -> Result<(), String> {
        let failed = |e: io::Error| format!("Couldn't use {}: {e}", session.output.display());
        let version_1 = session.watch.join(VERSION_1_OUTPUT);
        if version_1.is_dir() && !session.output.exists() {
            fs::rename(&version_1, &session.output).map_err(failed)?;
        }
        fs::create_dir_all(&session.output).map_err(failed)?;
        if session.output.canonicalize().map_err(failed)? == session.watch {
            // Results would be converted again, forever.
            return Err("The output folder can't be the watched folder itself. Choose another name.".into());
        }
        // Left by an app that was stopped mid-conversion; the lock proves none is in use.
        for entry in fs::read_dir(&session.output).map_err(failed)?.flatten() {
            if entry.file_name().to_string_lossy().starts_with(".work-") {
                let _ = fs::remove_dir_all(entry.path());
            }
        }
        Ok(())
    }

    fn rescan(&self, session: &Session) {
        let entries = match fs::read_dir(&session.watch) {
            Ok(entries) => entries,
            Err(e) => return log::warn!("Couldn't read {}: {e}", session.watch.display()),
        };
        let present: HashSet<_> = entries.flatten().map(|e| e.path()).collect();
        for path in &present {
            self.notice(session, path);
        }
        // Forget files that are gone, so a long session doesn't grow.
        let mut work = lock(&session.work);
        work.seen.retain(|p, _| present.contains(p));
        work.old.retain(|p, _| present.contains(p));
        work.unsupported.retain(|p| present.contains(p));
    }

    /// Looks at a path that may be new, and queues it if so.
    fn notice(&self, session: &Session, path: &Path) {
        if !session.is_relevant(path) {
            return;
        }
        // Links aren't followed: one could point at a private file elsewhere.
        let Ok(meta) = fs::symlink_metadata(path) else { return };
        if !meta.is_file() {
            return;
        }
        let supported = self.converter(path, &self.settings()).is_some();
        {
            let mut work = lock(&session.work);
            if work.seen.get(path) == Some(&(meta.len(), meta.modified().ok())) {
                return;
            }
            if let Some(old) = work.old.get(path)
                && file_id::get_file_id(path).is_ok_and(|id| id == *old)
            {
                return;
            }
            if !supported && !work.unsupported.insert(path.to_owned()) {
                return;
            }
        }
        if supported {
            session.enqueue(path, false);
            return;
        }
        let extension = extension(path);
        let what = if extension.is_empty() { "files like this".into() } else { format!(".{extension} files") };
        let id = self.activity.start(&file_name(path), "other");
        self.end_item(id, Status::Skipped, &format!("No converter for {what}"));
    }

    // Converting ----------------------------------------------------------

    /// Runs `main` with converters working beside it, and waits for them when it ends.
    fn with_workers(&self, session: &Session, main: impl FnOnce()) {
        thread::scope(|scope| {
            for _ in 0..self.settings().general.workers {
                scope.spawn(|| self.work(session));
            }
            main();
        });
    }

    fn work(&self, session: &Session) {
        loop {
            let job = {
                let mut work = lock(&session.work);
                loop {
                    if session.is_stopping() {
                        return;
                    }
                    if let Some(job) = work.queue.pop_front() {
                        break job;
                    }
                    work = session.wake.wait(work).unwrap_or_else(PoisonError::into_inner);
                }
            };
            self.process(session, &job);
            lock(&session.work).pending.remove(&job.path);
        }
    }

    fn end_item(&self, id: u64, status: Status, message: &str) {
        self.update_item(id, |item| {
            item.status = status;
            item.message = message.to_owned();
        });
    }

    pub(crate) fn update_item(&self, id: u64, change: impl FnOnce(&mut dropfold_core::activity::Item)) {
        let log = |item: &dropfold_core::activity::Item| match item.status {
            Status::Done if item.kind == "received" => log::info!("Received {}: {}", item.name, item.message),
            Status::Done => log::info!("Converted {} to {}", item.name, item.outputs.join(", ")),
            Status::Skipped => log::info!("Skipped {}: {}", item.name, item.message),
            Status::Failed => log::error!("Failed to convert {}: {}", item.name, item.message),
            Status::Queued | Status::Processing => {}
        };
        let result = self.activity.update(id, |item| {
            change(item);
            log(item);
        });
        if let Err(e) = result {
            log::error!("Couldn't save the activity: {e}");
        }
        self.notify_change();
    }

    fn process(&self, session: &Session, job: &Job) {
        let settings = self.settings();
        let path = &job.path;
        let Some(converter) = self.converter(path, &settings) else { return };
        let id = self.activity.start(&file_name(path), converter.kind());
        self.notify_change();

        let ready = wait_until_complete(session, path);
        if !job.chosen
            && let Ok(meta) = fs::metadata(path)
        {
            // Remembered even when skipped, so the next rescan doesn't report it again.
            lock(&session.work).seen.insert(path.clone(), (meta.len(), meta.modified().ok()));
        }
        let meta = match ready {
            Ready::Yes(meta) => meta,
            Ready::Gone => return self.end_item(id, Status::Skipped, "Removed before it could be converted"),
            Ready::Empty => return self.end_item(id, Status::Skipped, "The file is empty"),
            Ready::NeverFinished => return self.end_item(id, Status::Skipped, "Never finished copying"),
            Ready::Stopped => {
                self.activity.forget(id);
                lock(&session.work).queue.push_front(Job { path: path.clone(), chosen: job.chosen });
                return self.notify_change();
            }
        };
        if settings.general.skip_web_downloads
            && !job.chosen
            && let Some(agent) = platform::downloaded_by(path)
        {
            return self.end_item(id, Status::Skipped, &format!("Downloaded by {agent}, not AirDrop"));
        }

        let result = self.convert_file(session, job, &converter, &settings, id, meta.len());
        let mut work = lock(&session.work);
        let batch = &mut work.batch;
        match (&result, &converter) {
            (Ok(size), Converter::BuiltIn(Kind::Image)) => {
                batch.images += 1;
                batch.before += meta.len();
                batch.after += size;
            }
            (Ok(_), Converter::BuiltIn(Kind::Document)) => batch.documents += 1,
            (Ok(_), Converter::Plugin(_)) => batch.plugins += 1,
            (Err(ConvertError::Skip(_)), _) => return,
            (Err(_), _) => batch.failed += 1,
        }
        work.batch_changed = Some(Instant::now());
        drop(work);
        // The watching thread may be asleep until the next rescan.
        lock(&session.signal).finished = true;
        session.signalled.notify_all();
    }

    /// Converts one file and records the outcome. Returns the size of the main result.
    fn convert_file(
        &self,
        session: &Session,
        job: &Job,
        converter: &Converter,
        settings: &Settings,
        id: u64,
        size: u64,
    ) -> Result<u64, ConvertError> {
        let attempt = || -> Result<(Vec<String>, u64, String), ConvertError> {
            let fingerprint = history::fingerprint(&job.path)?;
            if !job.chosen
                && let Err(reason) = self.history.claim(&fingerprint, &session.output)?
            {
                return Err(ConvertError::Skip(reason));
            }
            self.update_item(id, |item| {
                item.status = Status::Processing;
                item.processor = converter.name().into();
                item.before = size;
            });
            let made = self.make(session, job, converter, settings);
            let names = made.as_ref().map_or(&[][..], |(names, ..)| names);
            // The files exist, so a history that can't be saved is no reason to report a failure.
            if let Err(e) = self.history.finish(&fingerprint, &file_name(&job.path), names) {
                log::error!("Couldn't save the history: {e}");
            }
            made
        };
        match attempt() {
            Ok((names, after, note)) => {
                self.share_results(&session.output, &names);
                self.update_item(id, |item| {
                    item.status = Status::Done;
                    item.after = after;
                    item.outputs = names;
                    item.message = note;
                });
                Ok(after)
            }
            Err(e) => {
                let status = if matches!(e, ConvertError::Skip(_)) { Status::Skipped } else { Status::Failed };
                self.end_item(id, status, &e.to_string());
                Err(e)
            }
        }
    }

    fn make(
        &self,
        session: &Session,
        job: &Job,
        converter: &Converter,
        settings: &Settings,
    ) -> Result<(Vec<String>, u64, String), ConvertError> {
        fs::create_dir_all(&session.output)?;
        let scratch = tempfile::Builder::new().prefix(".work-").tempdir_in(&session.output)?;
        let folder = scratch.path().canonicalize()?;
        let done = match converter {
            Converter::BuiltIn(kind) => worker::convert(&self.program, *kind, &job.path, &folder, settings)?,
            Converter::Plugin(plugin) => plugin.run(&job.path, &folder, settings)?,
        };
        let stem = job.path.file_stem().unwrap_or_default().to_string_lossy();
        let seo = matches!(converter, Converter::BuiltIn(Kind::Image)) && settings.images.seo_filenames;
        let stem = if seo { seo_slug(&stem) } else { stem.into_owned() };
        for made in &done.made {
            platform::copy_origin(&job.path, &made.path);
        }
        let after = fs::metadata(&done.made[0].path)?.len();
        let names = {
            let _one_at_a_time = lock(&self.placing);
            place(session, &stem, &done.made)?
        };
        Ok((names, after, done.note))
    }

    fn report_batch(&self, session: &Session) {
        let batch = {
            let mut work = lock(&session.work);
            work.batch_changed = None;
            std::mem::take(&mut work.batch)
        };
        if let Some(text) = batch.describe() {
            self.report(&text);
        }
    }

    pub(crate) fn report(&self, text: &str) {
        if let Some(report) = self.report.get()
            && self.settings().general.notifications
        {
            report(text);
        }
    }
}

fn file_name(path: &Path) -> String {
    path.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

/// The files that were in the folder before `since`.
fn files_before(folder: &Path, since: SystemTime) -> HashMap<PathBuf, file_id::FileId> {
    let Ok(entries) = fs::read_dir(folder) else { return HashMap::new() };
    entries
        .flatten()
        .filter(|e| e.metadata().is_ok_and(|m| m.is_file() && platform::arrived(&m).is_some_and(|t| t < since)))
        .filter_map(|e| file_id::get_file_id(e.path()).ok().map(|id| (e.path(), id)))
        .collect()
}

/// Waits until a file stops growing: it may still be arriving.
fn wait_until_complete(session: &Session, path: &Path) -> Ready {
    const CHECK: Duration = Duration::from_millis(150);
    const SETTLED: Duration = Duration::from_millis(600);
    const STILL_EMPTY: Duration = Duration::from_secs(3);
    const LIMIT: Duration = Duration::from_secs(300);
    let started = Instant::now();
    let mut last = None;
    let mut since = started;
    loop {
        let Ok(meta) = fs::metadata(path) else { return Ready::Gone };
        let now = Some((meta.len(), meta.modified().ok()));
        if now != last {
            (last, since) = (now, Instant::now());
        }
        // A file that hasn't changed for a while needs no further waiting.
        let settled = since.elapsed().max(platform::unchanged_for(&meta).unwrap_or_default());
        if meta.len() > 0 && settled >= SETTLED && !platform::being_written(path) {
            return Ready::Yes(meta);
        }
        if meta.len() == 0 && settled >= STILL_EMPTY {
            return Ready::Empty;
        }
        if started.elapsed() > LIMIT {
            return Ready::NeverFinished;
        }
        if session.wait(CHECK) {
            return Ready::Stopped;
        }
    }
}

/// Moves results to the output folder under names nobody uses: `IMG_1.HEIC` and `IMG_1.JPG`
/// become `IMG_1.webp` and `IMG_1-1.webp`.
fn place(session: &Session, stem: &str, made: &[worker::Made]) -> io::Result<Vec<String>> {
    // A plugin may give two files the same ending, and many disks ignore upper and lower case.
    let mut suffixes: Vec<String> = Vec::new();
    for made in made {
        let (start, extension) = made.suffix.rsplit_once('.').unwrap_or((&made.suffix, ""));
        let mut suffix = made.suffix.clone();
        let mut n = 2;
        while suffixes.iter().any(|s| s.eq_ignore_ascii_case(&suffix)) {
            suffix = format!("{start}-{n}.{extension}");
            n += 1;
        }
        suffixes.push(suffix);
    }
    let longest = suffixes.iter().max_by_key(|s| s.len()).map_or("", String::as_str);
    let stem = fit_name(stem, &format!("-9999{longest}"));
    let names = (0u32..)
        .map(|n| if n == 0 { stem.clone() } else { format!("{stem}-{n}") })
        .map(|s| suffixes.iter().map(|suffix| format!("{s}{suffix}")).collect::<Vec<_>>())
        .find(|names| names.iter().all(|n| fs::symlink_metadata(session.output.join(n)).is_err()))
        .ok_or_else(|| io::Error::other("no free file name"))?;
    for (made, name) in made.iter().zip(&names) {
        fs::rename(&made.path, session.output.join(name))?;
    }
    Ok(names)
}

/// Reads the process id another copy wrote to its lock file.
pub fn running_copy(paths: &Paths) -> Option<u32> {
    let mut text = String::new();
    let mut file = File::open(paths.engine_lock()).ok()?;
    if file.try_lock_shared().is_ok() {
        return None;
    }
    file.read_to_string(&mut text).ok()?;
    text.trim().parse().ok()
}
