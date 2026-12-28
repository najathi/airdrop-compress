# Changelog

## 3.1.1 - 2026-12-28

**Install this version by hand if you have 3.0.0 or 3.1.0.** They don't notice updates any more, because the project has a new address.

### Changed
- The project moved to https://github.com/najathi/dropfold, and its website and web app to https://najathi.github.io/dropfold/.

### Fixed
- The update check keeps working if the project's address changes again.

## 3.1.0 - 2026-12-28

### Added
- **Your devices work together.** Add your other computers and Android phones under **Devices**: new results appear on all of them, and the image and document settings stay the same. Files go directly from device to device on your own network, encrypted, with no server or account. See [Your other devices](docs/USER_GUIDE.md#your-other-devices).
- `dropfold devices` lists, adds and removes devices on the command line.
- The iPhone and iPad app (Xcode only) can take part too.

### Changed
- Android: the app now has network permissions, which it uses only for devices you add. Android 17 and later ask before the first time.
- Sizes count 1 KB as 1000 bytes everywhere, as macOS and phones do. A target size of 200 KB now means 200,000 bytes.
- Plugins can't produce any file type that Windows, macOS or Linux would run.

### Fixed
- Web app: documents show the size of the result.
- Website: tables fit on small phones.

## 3.0.0 - 2026-12-27

AirDrop Compress is now **Dropfold**, rewritten in Rust.

### Added
- **Windows and Linux** apps, with a system tray icon.
- **Android app:** choose files or share them from other apps. It asks for no permissions.
- **Web app:** converts files inside the browser, without uploading them.
- **iPhone and iPad app** in the source code. It runs from Xcode and isn't in the App Store yet.
- **A small panel** opens from the menu bar or tray, with status, savings, recent files and the format. The full window has every setting.
- Intel Macs are supported by the same download.

### Changed
- Much smaller download, less memory and faster conversion. See [Performance](docs/PERFORMANCE.md).
- Images are now converted in a separate, sandboxed process on the Mac, as documents already were.
- Plugins run on the Python installed on your Mac (3.9 or newer), not one inside the app. Libraries that the app used to include, such as Pillow, must come with the plugin.
- Settings, history, activity, plugins and the output folder carry over from version 2.

### Security
- Older documents (`.doc`, `.rtf`, `.odt`, `.webarchive`) are converted in the sandbox and can no longer load what they link to.
- Compiled files hidden in a plugin's cache folder are never installed or run.

### Removed
- The background service of version 1 is no longer found and removed automatically. See [Coming from AirDrop Compress](docs/INSTALL.md#coming-from-airdrop-compress).

## 2.1.1 - 2026-10-19

### Fixed
- **The app no longer blocks logout, restart or shutdown.** Quit requests from macOS were treated like closing the window (which only hides it), so the app refused to quit. This affected 2.0 and 2.1.0; please update.
- The window could stay blank when another app was using the same local port; the app now picks a free port each time.
- Unfinished work folders left by an interrupted conversion are cleaned up at the next start.
- Empty files are reported once, not again on every rescan.

## 2.1.0 - 2026-10-19

### Security
- **Stronger plugin sandbox.** The sandbox is now an allowlist. Plugins can no longer read the clipboard, talk to other apps or system services (Launch Services, Apple Events), or list or read shared and temporary folders.
- **Documents are converted in a sandboxed process** with a 5-minute limit, isolating PDF, Office, EPUB and ZIP parsers from the app.
- **Zip-bomb protection:** archives and Office files that would expand to an unsafe size are skipped (a 600 KB file previously kept a conversion busy for a minute and used about 1 GB of memory).
- **Plugin manifests are strictly validated** and everything shown in the app is escaped (a crafted manifest could inject content into the app window). The app window now has a Content-Security-Policy.
- Plugin installs from folders reject symbolic links. Plugins can't create executable or launcher file types. Outputs keep the source file's quarantine tag.
- Symbolic links in the AirDrop folder are never followed.
- The update check accepts only plain version numbers and links to this repository.
- Settings, history and logs are now readable only by your user account.

### Added
- "Built by" and **Build an app that meets your needs** sections in About, with business inquiry and contact links, plus a small *Need a custom solution?* link in the sidebar.
- Website with documentation: https://najathi.github.io/dropfold/
- Documentation: Install, User Guide, Formats, Troubleshooting, FAQ, Releasing, Deployment, Security audit; `CONTRIBUTING.md`, `SECURITY.md`, issue templates, CI.

### Fixed
- Empty files no longer block a conversion slot for five minutes.
- Choosing the AirDrop folder itself as the output folder no longer causes an endless conversion loop; the app shows an error instead.
- Very long file names are shortened instead of failing.
- Clearer error messages, for example "Not a valid image, or the file is damaged".
- Notifications show "→" correctly instead of `\u2192`.
- Long-running sessions no longer accumulate memory for deleted files.

## 2.0.0 - 2026-10-19

### Added
- **Menu bar app** with a dashboard and settings window: live status, today's savings, an activity list with progress and errors, drag and drop to convert, and pause/resume. It opens at login (optional) and has no Dock icon.
- **Image formats:** WebP (default), AVIF, JPEG, and **Auto**, which encodes each format and keeps the smallest.
- **Image options:** quality per format, compression effort, target file size, maximum dimension, responsive `srcset` sizes, metadata (keep / remove location / remove all), sRGB conversion, SEO-friendly file names, JPEG fallback, lossless WebP for PNG graphics, progressive JPEG, and skip-if-larger.
- A **Compare formats** tool that shows one of your images' size in each format.
- **Plugins:** manifest, versioned API, approval and permissions, sandboxed execution, install from a folder or `.zip`, auto-generated settings, and an example SVG minifier. See `docs/PLUGINS.md`.
- **Settings** saved in `~/Library/Application Support/AirDropCompress/settings.json` and shared by the app and the command line.
- **Installer:** `packaging/build.sh` builds `AirDrop Compress.app` and a `.dmg`, with Developer ID signing and notarisation available.
- In-app update check (GitHub releases) and uninstall.
- Test suite (pytest).
- Installer window with drag-to-Applications artwork and an illustrated "How to open" guide for the first launch.

### Changed
- The output folder is `airdrop-compress` (it was `Image Compressed`, which is renamed automatically).
- The code is now a package (`airdrop_compress/`); `airdrop_compress.py` was removed. The `./airdrop-compress` command line still works. After updating, run `./airdrop-compress restart` or switch to the app. The app offers to remove the v1 service.
- Only one watcher (app or command line) can run at a time.
- Files that arrive while processing is paused are no longer converted when you resume.

## 1.0.0
- Watches the AirDrop folder; converts images to WebP and documents to Markdown; LaunchAgent with install, enable, disable, status and logs commands.
