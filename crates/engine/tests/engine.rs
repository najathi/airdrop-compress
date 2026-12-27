use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use dropfold_core::activity::{Item, Status};
use dropfold_engine::engine::{Engine, State};
use dropfold_engine::paths::Paths;
use serde_json::json;

struct Setup {
    engine: Arc<Engine>,
    watch: PathBuf,
    out: PathBuf,
    root: tempfile::TempDir,
}

impl Drop for Setup {
    fn drop(&mut self) {
        self.engine.stop();
    }
}

fn engine_in(root: &Path, watch: &Path) -> Arc<Engine> {
    let engine = Engine::new(Paths::in_folder(root.join("data")), env!("CARGO_BIN_EXE_dropfold-engine").into());
    engine.update_settings(&json!({"general": {"watch_folder": watch.to_str().unwrap()}})).unwrap();
    engine
}

fn setup() -> Setup {
    let root = tempfile::tempdir().unwrap();
    let watch = root.path().canonicalize().unwrap().join("AirDrop");
    fs::create_dir(&watch).unwrap();
    let engine = engine_in(root.path(), &watch);
    Setup { engine, out: watch.join("airdrop-compress"), watch, root }
}

impl Setup {
    fn start(&self) {
        self.engine.start();
        assert!(wait_for(|| self.engine.state() == State::Running), "{:?}", self.engine.state());
    }

    fn item(&self, name: &str) -> Option<Item> {
        self.engine.activity.recent(99).into_iter().find(|i| i.name == name && i.status.is_final())
    }

    fn finished(&self, name: &str) -> Item {
        assert!(wait_for(|| self.item(name).is_some()), "{name} never finished");
        self.item(name).unwrap()
    }

    fn source(&self, name: &str, data: &[u8]) -> PathBuf {
        let path = self.root.path().join(name);
        fs::write(&path, data).unwrap();
        path
    }
}

fn wait_for(condition: impl Fn() -> bool) -> bool {
    let end = Instant::now() + Duration::from_secs(20);
    while Instant::now() < end {
        if condition() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    false
}

fn png(shade: u8) -> Vec<u8> {
    let image = image::RgbImage::from_fn(90, 60, |x, y| image::Rgb([shade, x as u8 * 2, y as u8 * 3]));
    let mut out = std::io::Cursor::new(Vec::new());
    image.write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

#[test]
fn converts_new_files_and_leaves_the_rest_alone() {
    let s = setup();
    s.start();
    s.engine.stop();
    fs::write(s.watch.join("old.png"), png(1)).unwrap();
    s.start(); // files from before a restart aren't new
    fs::write(s.watch.join("photo.png"), png(2)).unwrap();
    fs::write(s.watch.join("notes.txt"), "hello").unwrap();
    fs::write(s.watch.join("movie.mov"), "x").unwrap();
    fs::write(s.watch.join("half.png.crdownload"), png(3)).unwrap();

    let photo = s.finished("photo.png");
    assert_eq!((photo.status, photo.outputs), (Status::Done, vec!["photo.webp".to_owned()]));
    assert_eq!(s.finished("notes.txt").status, Status::Done);
    assert_eq!(s.finished("movie.mov").message, "No converter for .mov files");
    assert_eq!(fs::read_to_string(s.out.join("notes.md")).unwrap(), "hello\n");
    assert_eq!(fs::read(s.watch.join("photo.png")).unwrap(), png(2), "the original is untouched");
    assert!(!s.out.join("old.webp").exists() && s.item("half.png.crdownload").is_none());
    let left: Vec<_> = fs::read_dir(&s.out).unwrap().flatten().map(|e| e.file_name()).collect();
    assert_eq!(left.len(), 2, "no work folders left: {left:?}");
}

#[test]
fn files_that_arrive_during_launch_are_new() {
    let s = setup();
    fs::write(s.watch.join("early.png"), png(1)).unwrap();
    s.start();
    assert_eq!(s.finished("early.png").status, Status::Done);
}

#[test]
fn duplicates_are_skipped_and_names_never_clash() {
    let s = setup();
    s.start();
    fs::write(s.watch.join("a.png"), png(1)).unwrap();
    s.finished("a.png");
    fs::write(s.watch.join("copy.png"), png(1)).unwrap();
    assert_eq!(s.finished("copy.png").message, "Already converted to a.webp");
    fs::write(s.watch.join("a.PNG.png"), png(9)).unwrap();
    let mut jpeg = std::io::Cursor::new(Vec::new());
    image::RgbImage::new(20, 20).write_to(&mut jpeg, image::ImageFormat::Jpeg).unwrap();
    fs::write(s.watch.join("a.jpg"), jpeg.into_inner()).unwrap();
    assert_eq!(s.finished("a.jpg").outputs, ["a-1.webp"]);
}

#[test]
fn chosen_files_are_converted_again() {
    let s = setup();
    s.start();
    let file = s.source("pick.png", &png(4));
    for name in ["pick.webp", "pick-1.webp"] {
        // Refused only for the instant in which the previous run is being cleared away.
        assert!(wait_for(|| s.engine.convert(&[file.clone(), s.root.path().join("missing.png")]) == 1));
        assert!(wait_for(|| s.out.join(name).exists()), "{name}");
        assert!(wait_for(|| s.engine.activity.stats().busy == 0));
    }
}

#[test]
fn pause_means_paused() {
    let s = setup();
    s.start();
    s.engine.set_paused(true).unwrap();
    assert_eq!(s.engine.state(), State::Paused);
    fs::write(s.watch.join("while-paused.png"), png(5)).unwrap();
    std::thread::sleep(Duration::from_millis(50));
    s.engine.set_paused(false).unwrap();
    assert!(wait_for(|| s.engine.state() == State::Running));
    fs::write(s.watch.join("after.png"), png(6)).unwrap();
    s.finished("after.png");
    assert!(s.item("while-paused.png").is_none());
}

#[test]
fn changed_settings_and_pauses_lose_no_files() {
    let s = setup();
    s.engine.update_settings(&json!({"general": {"workers": 1}})).unwrap();
    s.start();
    let names: Vec<_> = (0..12).map(|n| format!("p{n}.png")).collect();
    for (n, name) in names.iter().enumerate() {
        fs::write(s.watch.join(name), png(20 + n as u8)).unwrap();
    }
    s.finished("p0.png");
    s.engine.update_settings(&json!({"general": {"workers": 2}})).unwrap();
    s.engine.set_paused(true).unwrap();
    assert!(names.iter().any(|n| s.item(n).is_none()), "nothing was left to continue with");
    s.engine.set_paused(false).unwrap();
    for name in &names {
        assert_eq!(s.finished(name).status, Status::Done, "{name}");
    }
    assert_eq!(s.engine.activity.recent(99).len(), names.len());
}

#[test]
fn files_that_arrive_while_a_setting_changes_are_new() {
    let s = setup();
    s.start();
    for n in 0..3u8 {
        fs::write(s.watch.join(format!("a{n}.png")), png(60 + n)).unwrap();
        s.engine.update_settings(&json!({"general": {"workers": n + 1}})).unwrap();
    }
    (0..3).for_each(|n| assert_eq!(s.finished(&format!("a{n}.png")).status, Status::Done));
}

#[test]
fn settings_from_another_copy_are_kept() {
    let s = setup();
    let other = Engine::new(Paths::in_folder(s.root.path().join("data")), "unused".into());
    other.update_settings(&json!({"images": {"webp_quality": 55}})).unwrap();
    s.engine.update_settings(&json!({"documents": {"max_size_mb": 7}})).unwrap();
    let settings = s.engine.settings();
    assert_eq!((settings.images.webp_quality, settings.documents.max_size_mb), (55, 7));
}

#[cfg(target_os = "macos")]
#[test]
fn older_documents_convert_without_loading_what_they_link_to() {
    let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    server.set_nonblocking(true).unwrap();
    let s = setup();
    let page = format!("<h1>Report</h1><p>Text</p><img src='http://{}/x.png'>", server.local_addr().unwrap());
    let html = s.source("page.html", page.as_bytes());
    s.start();
    for kind in ["webarchive", "rtf", "doc", "odt"] {
        let file = s.root.path().join(format!("old-{kind}.{kind}"));
        let mut command = std::process::Command::new("/usr/bin/textutil");
        assert!(
            command.args(["-noload", "-convert", kind, "-output"]).arg(&file).arg(&html).status().unwrap().success()
        );
        assert_eq!(s.engine.convert(&[file]), 1);
        let item = s.finished(&format!("old-{kind}.{kind}"));
        assert_eq!(item.status, Status::Done, "{}", item.message);
        assert!(fs::read_to_string(s.out.join(&item.outputs[0])).unwrap().contains("Report"));
    }
    assert!(server.accept().is_err(), "a document made a network request");
}

#[test]
fn only_one_copy_converts() {
    let s = setup();
    s.start();
    let other = engine_in(s.root.path(), &s.watch);
    other.start();
    assert!(wait_for(|| other.state() == State::Locked));
    other.stop();
    assert!(other.scan().is_err());
}

#[test]
fn problems_are_explained() {
    let s = setup();
    s.start();
    fs::write(s.watch.join("broken.jpg"), "not a photo").unwrap();
    fs::write(s.watch.join("empty.png"), "").unwrap();
    let broken = s.finished("broken.jpg");
    assert_eq!(broken.status, Status::Failed);
    assert_eq!(broken.message, "Not a valid image, or the file is damaged");
    assert_eq!(s.finished("empty.png").message, "The file is empty");
}

#[test]
fn output_folder_cannot_be_the_watched_folder() {
    let s = setup();
    s.engine.update_settings(&json!({"general": {"output_folder": s.watch.to_str().unwrap()}})).unwrap();
    assert_eq!(s.engine.state(), State::Stopped, "settings alone start nothing");
    s.engine.start();
    assert!(wait_for(|| matches!(s.engine.state(), State::Error(m) if m.contains("can't be the watched folder"))));
}

#[test]
fn keeps_results_of_version_1() {
    let s = setup();
    fs::create_dir(s.watch.join("Image Compressed")).unwrap();
    fs::write(s.watch.join("Image Compressed/earlier.webp"), "x").unwrap();
    s.start();
    assert!(s.out.join("earlier.webp").exists());
}

#[test]
fn reports_a_batch_once_soon_after_it_ends() {
    let s = setup();
    let reports = Arc::new(Mutex::new(Vec::new()));
    let sink = reports.clone();
    s.engine.on_batch(move |text| sink.lock().unwrap().push(text.to_owned()));
    s.start();
    fs::write(s.watch.join("a.png"), png(1)).unwrap();
    fs::write(s.watch.join("b.txt"), "hi").unwrap();
    s.finished("a.png");
    let done = Instant::now();
    assert!(wait_for(|| !reports.lock().unwrap().is_empty()));
    assert!(done.elapsed() < Duration::from_secs(8));
    let reports = reports.lock().unwrap();
    assert_eq!(reports.len(), 1);
    assert!(reports[0].starts_with("1 image: ") && reports[0].ends_with("1 document converted to Markdown"));
}

#[test]
fn compares_formats_without_saving_anything() {
    let s = setup();
    let sizes = s.engine.compare(&s.source("photo.png", &png(7))).unwrap();
    assert!(sizes.len() == 3 && sizes.iter().all(|(_, size)| *size > 0));
    assert!(!s.out.exists());
}

#[test]
fn scan_converts_what_is_there() {
    let s = setup();
    fs::write(s.watch.join("a.png"), png(1)).unwrap();
    fs::write(s.watch.join("b.csv"), "x,y\n1,2\n").unwrap();
    s.engine.scan().unwrap();
    assert!(s.out.join("a.webp").exists() && s.out.join("b.md").exists());
}

#[cfg(unix)]
#[test]
fn links_are_never_followed() {
    let s = setup();
    let secret = s.source("secret.txt", b"private");
    s.start();
    std::os::unix::fs::symlink(secret, s.watch.join("link.txt")).unwrap();
    fs::write(s.watch.join("after.txt"), "x").unwrap();
    s.finished("after.txt");
    assert!(s.item("link.txt").is_none() && !s.out.join("link.md").exists());
}

#[cfg(target_os = "macos")]
mod macos {
    use super::*;

    fn arrive(s: &Setup, name: &str, data: &[u8], agent: &str) {
        let staged = s.source(name, data);
        let tag = format!("0081;6ad5b83d;{agent};X");
        xattr::set(&staged, "com.apple.quarantine", tag.as_bytes()).unwrap();
        fs::rename(staged, s.watch.join(name)).unwrap();
    }

    #[test]
    fn web_downloads_are_skipped_and_airdrop_tags_kept() {
        let s = setup();
        s.start();
        arrive(&s, "web.png", &png(1), "Chrome");
        assert_eq!(s.finished("web.png").message, "Downloaded by Chrome, not AirDrop");
        let long = format!("{}.png", "x".repeat(250));
        arrive(&s, &long, &png(2), "sharingd");
        let made = s.finished(&long).outputs.remove(0);
        assert!(made.len() <= 255);
        let tag = xattr::get(s.out.join(made), "com.apple.quarantine").unwrap().unwrap();
        assert!(String::from_utf8_lossy(&tag).contains("sharingd"));
    }

    #[test]
    fn older_documents_use_the_system_converter() {
        let s = setup();
        s.start();
        fs::write(s.watch.join("letter.rtf"), r"{\rtf1\ansi Hello \b bold\b0  world}").unwrap();
        let item = s.finished("letter.rtf");
        assert_eq!(item.status, Status::Done, "{}", item.message);
        assert!(fs::read_to_string(s.out.join("letter.md")).unwrap().contains("**bold**"));
    }

    /// Runs `/bin/cat`-like reads through the same sandbox by asking the worker for a file it
    /// wasn't given.
    #[test]
    fn the_worker_reads_only_its_own_file() {
        let s = setup();
        let secret = s.source("secret.txt", b"private");
        let given = s.source("given.txt", b"public");
        let scratch = tempfile::tempdir_in(s.root.path()).unwrap();
        let ask = |input: &Path, granted: &Path| {
            let settings = s.engine.settings();
            dropfold_engine::worker::probe(
                env!("CARGO_BIN_EXE_dropfold-engine").as_ref(),
                granted,
                input,
                scratch.path(),
                &settings,
            )
        };
        assert!(ask(&given, &given).is_ok());
        let error = ask(&secret, &given).unwrap_err();
        assert!(error.contains("Operation not permitted"), "{error}");
    }
}
