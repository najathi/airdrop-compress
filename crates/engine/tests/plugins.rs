#![cfg(target_os = "macos")]

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use dropfold_core::settings::Settings;
use dropfold_engine::plugins::{InstallError, Plugins, Status};
use dropfold_engine::worker::ConvertError;
use serde_json::{Value, json};

struct Setup {
    root: tempfile::TempDir,
    plugins: Plugins,
    settings: Settings,
}

fn manifest(change: Value) -> Value {
    let mut manifest = json!({"id": "test-plugin", "name": "Test", "version": "1.0.0", "api_version": 1,
        "file_types": [".abc"], "outputs": [".txt"], "timeout": 20});
    manifest.as_object_mut().unwrap().extend(change.as_object().unwrap().clone());
    manifest
}

fn write(folder: &Path, change: Value, code: &str) {
    fs::create_dir_all(folder).unwrap();
    fs::write(folder.join("plugin.json"), manifest(change).to_string()).unwrap();
    fs::write(folder.join("plugin.py"), code).unwrap();
}

const COPY: &str = "def process(ctx):\n    ctx.output('.txt').write_text(ctx.input.read_text().upper())\n";

impl Setup {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        Self { plugins: Plugins::new(root.path().join("plugins")), settings: Settings::default(), root }
    }

    /// Installs and approves a plugin.
    fn with(change: Value, code: &str) -> Self {
        let mut s = Self::new();
        write(&s.plugins.folder().join("test-plugin"), change, code);
        s.plugins.discover();
        s.approve();
        s
    }

    fn approve(&mut self) {
        let state = self.plugins.get("test-plugin").unwrap().approval(&self.settings).unwrap();
        self.settings.plugins.insert("test-plugin".into(), state);
    }

    fn status(&self) -> Status {
        self.plugins.list()[0].status(&self.settings)
    }

    fn source(&self) -> PathBuf {
        let path = self.root.path().join("in.abc");
        fs::write(&path, "hello").unwrap();
        path
    }

    fn run(&self) -> Result<Vec<String>, String> {
        let scratch = tempfile::tempdir_in(self.root.path()).unwrap();
        let folder = scratch.path().canonicalize().unwrap();
        let result = self.plugins.get("test-plugin").unwrap().run(&self.source(), &folder, &self.settings);
        match result {
            Ok(done) => Ok(done.made.iter().map(|m| fs::read_to_string(&m.path).unwrap()).collect()),
            Err(ConvertError::Skip(reason)) => Err(format!("skipped: {reason}")),
            Err(e) => Err(e.to_string()),
        }
    }
}

#[test]
fn bad_manifests_are_explained() {
    let cases = [
        (json!({"id": "Bad Id"}), "'id'"),
        (json!({"version": "one"}), "'version'"),
        (json!({"file_types": ["svg"]}), "'file_types'"),
        (json!({"outputs": []}), "'outputs'"),
        (json!({"outputs": [".command"]}), "run code"),
        (json!({"permissions": ["root"]}), "unknown permission"),
        (json!({"timeout": 9999}), "'timeout'"),
        (json!({"entry": "../../evil.py"}), "inside the plugin folder"),
        (json!({"settings": [{"key": "a b", "type": "bool"}]}), "'key'"),
        (json!({"settings": [{"key": "a", "type": "int", "default": "x"}]}), "'default'"),
        (json!({"settings": [{"key": "a", "type": "choice", "options": []}]}), "'options'"),
    ];
    for (change, expected) in cases {
        let s = Setup::new();
        write(&s.plugins.folder().join("p"), change, COPY);
        s.plugins.discover();
        assert!(matches!(s.status(), Status::Unusable(m) if m.contains(expected)), "{expected}: {:?}", s.status());
    }
}

#[test]
fn plugins_for_other_versions_dont_run() {
    for change in [json!({"api_version": 9}), json!({"min_app_version": "99.0.0"})] {
        let s = Setup::new();
        write(&s.plugins.folder().join("p"), change, COPY);
        s.plugins.discover();
        assert!(matches!(s.status(), Status::Unusable(m) if m.starts_with("Needs")));
    }
}

#[test]
fn off_until_approved_and_again_after_a_change() {
    let mut s = Setup::new();
    let folder = s.plugins.folder().join("test-plugin");
    write(&folder, json!({}), COPY);
    s.plugins.discover();
    assert_eq!(s.status(), Status::Off);
    assert!(s.run().unwrap_err().contains("isn't approved"));
    s.approve();
    assert_eq!(s.status(), Status::On);
    assert_eq!(s.run().unwrap(), ["HELLO"]);
    fs::write(folder.join("extra.py"), "x = 1").unwrap();
    assert!(s.run().unwrap_err().contains("changed on disk"));
    s.plugins.discover();
    assert_eq!(s.status(), Status::Changed);
    assert!(s.plugins.for_extension("abc", &s.settings).is_none());
    s.approve();
    assert!(s.plugins.for_extension("abc", &s.settings).is_some());
}

#[test]
fn the_sandbox_blocks_everything_else() {
    let attempts = [
        ("open('ROOT/escaped', 'w')", "PermissionError"),
        ("open('SECRET').read()", "PermissionError"),
        ("__import__('os').listdir('ROOT')", "PermissionError"),
        ("__import__('socket').create_connection(('1.1.1.1', 443), 3)", "PermissionError"),
        ("__import__('subprocess').run(['/bin/ls'])", "PermissionError"),
        ("ctx.input.write_text('changed')", "PermissionError"),
    ];
    for (code, expected) in attempts {
        let s = Setup::new();
        let root = s.root.path().canonicalize().unwrap();
        fs::write(root.join("secret"), "private").unwrap();
        let code =
            code.replace("SECRET", root.join("secret").to_str().unwrap()).replace("ROOT", root.to_str().unwrap());
        let s = {
            let folder = s.plugins.folder().join("test-plugin");
            write(
                &folder,
                json!({}),
                &format!("def process(ctx):\n    {code}\n    ctx.output('.txt').write_text('escaped')\n"),
            );
            s.plugins.discover();
            let mut s = s;
            s.approve();
            s
        };
        let error = s.run().unwrap_err();
        assert!(error.contains(expected), "{code}: {error}");
        assert_eq!(fs::read_to_string(root.join("in.abc")).unwrap(), "hello");
    }
}

#[test]
fn approved_permissions_are_granted() {
    let code = "import subprocess\ndef process(ctx):\n    out = subprocess.run(['/bin/echo', 'hi'], \
                capture_output=True, text=True).stdout\n    ctx.output('.txt').write_text(out)\n";
    let s = Setup::with(json!({"permissions": ["subprocess"]}), code);
    assert_eq!(s.run().unwrap(), ["hi\n"]);
}

#[test]
fn results_are_checked() {
    let undeclared = "def process(ctx):\n    ctx.output('.html').write_text('x')\n";
    assert!(Setup::with(json!({}), undeclared).run().unwrap_err().contains(".html"));
    let link = "import os\ndef process(ctx):\n    os.symlink('/etc/hosts', ctx.output('.txt'))\n";
    assert!(Setup::with(json!({}), link).run().unwrap_err().contains("isn't a regular file"));
    let escape = "def process(ctx):\n    ctx.outputs.append({'file': '../host.py', 'suffix': '.txt'})\n";
    assert!(Setup::with(json!({}), escape).run().unwrap_err().contains("invalid file name"));
    let nothing = "def process(ctx):\n    pass\n";
    assert!(Setup::with(json!({}), nothing).run().unwrap_err().contains("made no files"));
}

#[test]
fn skips_crashes_and_slow_plugins() {
    let run = |change, code| Setup::with(change, code).run().unwrap_err();
    assert_eq!(run(json!({}), "def process(ctx):\n    ctx.skip('not today')\n"), "skipped: Test: not today");
    assert!(run(json!({}), "def process(ctx):\n    1 / 0\n").contains("ZeroDivisionError"));
    assert!(run(json!({}), "import os\ndef process(ctx):\n    os._exit(3)\n").contains("stopped unexpectedly"));
    let slow = "import time\ndef process(ctx):\n    time.sleep(30)\n";
    assert!(run(json!({"timeout": 1}), slow).contains("longer than 1 seconds"));
}

#[test]
fn installs_folders_and_zips_but_nothing_unsafe() {
    let s = Setup::new();
    let source = s.root.path().join("source");
    write(&source, json!({}), COPY);
    assert_eq!(s.plugins.install(&source, false).unwrap(), "test-plugin");
    assert!(matches!(s.plugins.install(&source, false), Err(InstallError::Exists(_))));
    s.plugins.install(&source, true).unwrap();

    let zip = |entries: &[(&str, &str)]| {
        let path = s.root.path().join("p.zip");
        let mut zip = zip::ZipWriter::new(fs::File::create(&path).unwrap());
        for (name, data) in entries {
            zip.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
            zip.write_all(data.as_bytes()).unwrap();
        }
        zip.finish().unwrap();
        path
    };
    let json = manifest(json!({"id": "zipped"})).to_string();
    let good = zip(&[("wrapped/plugin.json", &json), ("wrapped/plugin.py", COPY)]);
    assert_eq!(s.plugins.install(&good, false).unwrap(), "zipped");
    let hidden = zip(&[("plugin.json", &json), ("plugin.py", COPY), ("__pycache__/helper.cpython-313.pyc", "x")]);
    s.plugins.install(&hidden, true).unwrap();
    assert!(!s.plugins.folder().join("zipped/__pycache__").exists());
    let bad = zip(&[("plugin.json", &json), ("plugin.py", COPY), ("../../evil.py", "x")]);
    assert!(s.plugins.install(&bad, true).unwrap_err().to_string().contains("Unsafe path"));
    assert!(!s.root.path().join("evil.py").exists());

    std::os::unix::fs::symlink("/etc/hosts", source.join("link")).unwrap();
    assert!(s.plugins.install(&source, true).unwrap_err().to_string().contains("links"));
    let plugin = s.plugins.get("zipped").unwrap();
    s.plugins.remove(&plugin).unwrap();
    assert!(s.plugins.get("zipped").is_none());
}

#[test]
fn the_example_plugin_works_as_in_version_2() {
    let mut s = Setup::new();
    let example = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/plugins/svg-minify");
    let id = s.plugins.install(&example, false).unwrap();
    let plugin = s.plugins.get(&id).unwrap();
    s.settings.plugins.insert(id, plugin.approval(&s.settings).unwrap());
    let svg = s.root.path().join("logo.svg");
    fs::write(
        &svg,
        "<svg xmlns=\"http://www.w3.org/2000/svg\">\n  <!-- note -->\n  <path d=\"M1.23456 2\"/>\n</svg>",
    )
    .unwrap();
    let scratch = tempfile::tempdir_in(s.root.path()).unwrap();
    let done = plugin.run(&svg, &scratch.path().canonicalize().unwrap(), &s.settings).unwrap();
    let made = fs::read_to_string(&done.made[0].path).unwrap();
    assert!(made.contains("1.23") && !made.contains("1.2345") && !made.contains("note"), "{made}");
}
