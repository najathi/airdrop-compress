//! The command line.

use std::env;
use std::fs::File;
use std::io::{self, Write};
use std::process::ExitCode;
use std::sync::Mutex;

use dropfold_sync::{Devices, Pairing, Reach};

use crate::about::{APP_NAME, VERSION};
use crate::engine::{Engine, State};
use crate::paths::Paths;
use crate::worker;

const HELP: &str = "\
Turns files you receive into web-ready images and Markdown.

Usage: dropfold <command>

  run       Watch the folder and convert files as they arrive
  scan      Convert the files already in the folder, then stop
  devices   List your other devices
  devices pair [address]
            Add a device on the same network
  devices remove <name>
            Forget a device
  plugin validate <folder>
            Check a plugin while you write it
  settings  Show where the settings are and what they are
  version   Show the version";

struct Logger(Mutex<Box<dyn Write + Send>>);

impl log::Log for Logger {
    fn enabled(&self, metadata: &log::Metadata<'_>) -> bool {
        // From libraries only errors, such as why a window can't be drawn.
        let own = metadata.target().starts_with("dropfold");
        metadata.level() <= if own { log::Level::Info } else { log::Level::Error }
    }

    fn log(&self, record: &log::Record<'_>) {
        if self.enabled(record.metadata()) {
            let now = dropfold_core::activity::timestamp();
            let mut out = self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            // Nowhere to report a log that can't be written.
            let _ = writeln!(out, "{now} {} {}", record.level(), record.args());
        }
    }

    fn flush(&self) {}
}

fn log_to(out: Box<dyn Write + Send>) {
    if log::set_boxed_logger(Box::new(Logger(Mutex::new(out)))).is_ok() {
        log::set_max_level(log::LevelFilter::Info);
    }
}

/// Logs to the app's log file, keeping one older file.
pub fn log_to_file(paths: &Paths) -> io::Result<()> {
    paths.create()?;
    let file = paths.log_file();
    if file.metadata().is_ok_and(|m| m.len() > 2_000_000) {
        std::fs::rename(&file, file.with_extension("log.1"))?;
    }
    log_to(Box::new(File::options().create(true).append(true).open(file)?));
    Ok(())
}

/// Runs the worker if this process was started as one. Call this first in `main`.
pub fn run_worker() -> Option<ExitCode> {
    (env::args_os().nth(1)? == worker::FLAG).then(|| match worker::main() {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => ExitCode::FAILURE,
    })
}

pub fn main() -> ExitCode {
    if let Some(code) = run_worker() {
        return code;
    }
    let arguments: Vec<_> = env::args().skip(1).collect();
    match run(&arguments) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}

fn devices(engine: &Engine, arguments: &[String]) -> Result<(), String> {
    let devices = engine
        .open_devices(Reach::Network)
        .ok_or("Dropfold is already running. Use Devices in its window, or quit it first.")?;
    let list = devices.status().devices;
    match arguments {
        [] if list.is_empty() => println!("No devices yet. Add one with: dropfold devices pair"),
        [] => list.iter().for_each(|d| println!("{} ({} files waiting)", d.name, d.waiting)),
        [pair] if pair == "pair" => return add_device(devices, None),
        [pair, address] if pair == "pair" => return add_device(devices, Some(address)),
        [remove, name] if remove == "remove" => {
            let device =
                list.iter().find(|d| d.name == *name).ok_or_else(|| format!("No device is called {name}"))?;
            devices.remove(&device.key).map_err(|e| e.to_string())?;
            println!("Removed {name}");
        }
        _ => return Err("Usage: dropfold devices [pair [address] | remove <name>]".into()),
    }
    Ok(())
}

/// Pairs in the terminal: prints what the window would show, and reads the answers.
fn add_device(devices: &Devices, address: Option<&str>) -> Result<(), String> {
    let (lines, typed) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for line in io::stdin().lines().map_while(Result::ok) {
            if lines.send(line.trim().to_lowercase()).is_err() {
                return;
            }
        }
    });
    devices.start();
    match address {
        Some(address) => devices.pair_address(address)?,
        None => devices.open_pairing(),
    }
    let before = devices.status();
    println!("This is {}, at {}.", before.name, before.address.as_deref().unwrap_or("an unknown address"));
    println!(
        "On the other device, open Devices and choose Add a device. Then pick this one there, or that one here:"
    );
    let (mut shown, mut asked) = (Vec::new(), None);
    let mut status = before;
    loop {
        for nearby in &status.nearby {
            if !shown.contains(nearby) {
                shown.push(nearby.clone());
                println!("  {}. {}", shown.len(), nearby.name);
            }
        }
        match &status.pairing {
            Pairing::Asking { name, code, answered: false } if asked.as_ref() != Some(code) => {
                println!("{name} should show {code}. Does it? [y/n]");
                asked = Some(code.clone());
            }
            Pairing::Closed => {
                println!("{}", status.notice.as_deref().unwrap_or("Pairing timed out"));
                devices.stop();
                let paired = status.notice.is_some_and(|n| n.starts_with("Paired"));
                return if paired { Ok(()) } else { Err("Nothing was added".into()) };
            }
            Pairing::Open if status.notice.is_some() => {
                devices.stop();
                return Err(status.notice.unwrap_or_default());
            }
            _ => {}
        }
        if let Ok(line) = typed.try_recv() {
            match &status.pairing {
                Pairing::Asking { .. } if line.starts_with('y') => devices.answer_pairing(true),
                Pairing::Asking { .. } => devices.answer_pairing(false),
                _ => match line.parse::<usize>().ok().and_then(|n| shown.get(n.wrapping_sub(1))) {
                    Some(nearby) => devices.pair(&nearby.id),
                    None => println!("Enter one of the numbers above"),
                },
            }
        }
        status = devices.wait(status.revision, std::time::Duration::from_millis(200));
    }
}

fn run(arguments: &[String]) -> Result<(), String> {
    let command = arguments.first().map_or("help", String::as_str);
    let text = |e: io::Error| e.to_string();
    let engine = || -> Result<_, String> {
        log_to(Box::new(io::stdout()));
        Ok(Engine::new(Paths::standard(), env::current_exe().map_err(text)?))
    };
    match command {
        "run" => {
            let engine = engine()?;
            engine.start();
            loop {
                std::thread::sleep(std::time::Duration::from_secs(1));
                if let State::Error(message) = engine.state() {
                    return Err(message);
                }
            }
        }
        "scan" => engine()?.scan(),
        "devices" => devices(&*engine()?, &arguments[1..]),
        "plugin" => match &arguments[1..] {
            [validate, folder] if validate == "validate" => {
                let manifest = crate::plugins::Manifest::read(folder.as_ref())?;
                if let Some(reason) = manifest.incompatible() {
                    return Err(reason);
                }
                println!("{} {} is valid", manifest.name, manifest.version);
                Ok(())
            }
            _ => Err("Usage: dropfold plugin validate <folder>".into()),
        },
        "settings" => {
            let paths = Paths::standard();
            let settings = crate::settings_file::SettingsFile::open(paths.settings()).current();
            println!("{}", paths.settings().display());
            println!("{}", serde_json::to_string_pretty(&settings).map_err(|e| e.to_string())?);
            Ok(())
        }
        "version" | "--version" | "-V" => {
            println!("{APP_NAME} {VERSION}");
            Ok(())
        }
        "help" | "--help" | "-h" => {
            println!("{APP_NAME} {VERSION}\n{HELP}");
            Ok(())
        }
        other => Err(format!("Unknown command: {other}\n\n{HELP}")),
    }
}
