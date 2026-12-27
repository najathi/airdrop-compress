# Architecture

One converter, written in Rust, is shared by every app. Each platform adds only what is specific to it.

```
crates/
├── core/       the converters, settings, history and file naming. No system calls, so it runs anywhere
├── engine/     the desktop engine: folder watcher, worker processes, sandbox, plugins, command line
├── desktop/    the Mac, Windows and Linux app: tray icon, panel and window (GPUI)
├── sync/       paired devices: finding them, the encrypted connection, what is sent
├── web/        the core as WebAssembly
└── mobile/     the core and sync as a library for Android (JNI) and iOS (C)
apps/
├── android/    the Android app (Kotlin, Jetpack Compose)
└── ios/        the iPhone and iPad app (SwiftUI)
site/           the website, and the web app in site/app/
packaging/      installers for the desktop apps
```

## Why it is built this way

**Rust for the core.** The converters were the largest and slowest part of the Python app. Every codec in use is written in Rust, so the same code compiles for all six platforms without a C toolchain.

**GPUI for the desktop.** GPUI draws natively on macOS, Windows and Linux and needs no web view. It has no tray icon, so `tray-icon` provides it on macOS and Windows, and `ksni` on Linux. `ksni` speaks the tray protocol directly and needs no GTK.

**Not GPUI for phones and browsers.** GPUI doesn't support Android, iOS or the web. Those apps are thin native ones: Compose, SwiftUI and plain HTML, around the same core.

## Flow of a file on the desktop

1. **Detect.** The system reports a new or changed file, and a rescan every 30 seconds catches missed events. Files that were there before the start are left alone.
2. **Route.** Enabled plugins are asked first, then the built-in converters.
3. **Wait and filter.** The engine waits until the file stops growing. On a Mac it skips files that other apps downloaded. It compares the file's SHA-256 with the history to skip repeats.
4. **Convert.** The app starts itself again as a worker for this one file. The worker gets a private folder for its results. It is stopped after 5 minutes.
5. **Place.** The engine picks one free name for all results of a file and moves them into place, which never overwrites anything. It then updates the history and activity.

A worker costs a few milliseconds to start. In return, a damaged file can crash only its own worker, and the memory for a large photo is given back as soon as it's done.

## Devices

`dropfold-sync` connects paired devices directly, over TCP on the local network. The engine and the phone apps implement its `Host` trait, which says where a file goes and what happens with settings.

- **Finding:** mDNS service `_dropfold._tcp` under a random-looking id. The device's name is announced only while a device is being added. iOS lets apps do this only through its own Bonjour service, so there the app does it.
- **Connection:** Noise XX (`Noise_XX_25519_ChaChaPoly_BLAKE2s`). Each device has a key of its own, and accepts only the keys of paired devices.
- **Pairing:** both devices show six digits made from the handshake and a random number from each side. Each side commits to its number before it sees the other's, so somebody in between has one guess in a million.
- **Files:** results made after pairing wait in an outbox (up to 2,000 files and 30 days) until each device has them. A file is checked with SHA-256 before it appears. Received files are never sent on, and deletions are never passed on.
- **Settings:** only the `images` and `documents` sections. The latest change wins.

## Safety

- On macOS a worker runs under `sandbox-exec` with a profile that denies everything except its own file, its result folder and system libraries. Windows and Linux have the separate process but no sandbox yet.
- A lock file lets only one engine convert at a time, including version 2 of the app.
- Settings, history and activity are written to a temporary file and then renamed.
- Originals are only ever opened for reading.

See [SECURITY.md](../SECURITY.md).

## Settings

`settings.json` has the same layout on every platform and in version 2. `dropfold_core::settings` checks each value and replaces an invalid one by its default. The phone and web apps save the part they offer.

## Versions

The version in the workspace's `Cargo.toml` is the only one. The desktop apps, installers, Android app and website read it from there. The iOS version is set in `apps/ios/App.xcconfig`, because the App Store doesn't accept suffixes such as `-beta.1`.
