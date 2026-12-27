# Building and releasing

You need [Rust](https://rustup.rs); `rust-toolchain.toml` picks the version.

## Desktop

```bash
cargo test --workspace          # tests
cargo run -p dropfold           # run the app
cargo build --release -p dropfold
```

Use a separate profile while developing, so your own settings and folders are untouched:

```bash
DROPFOLD_HOME=/tmp/dropfold DROPFOLD_WATCH=/tmp/dropfold-inbox cargo run -p dropfold
```

On Linux, first install the libraries listed in `.github/workflows/desktop.yml`.

| Package | Command |
|---|---|
| Mac `.dmg` for this Mac | `packaging/macos.sh` |
| Mac `.dmg` for all Macs | `TARGETS="aarch64-apple-darwin x86_64-apple-darwin" packaging/macos.sh` |
| Windows and Linux | see the steps in `.github/workflows/desktop.yml` |

## Web app and website

```bash
cargo install wasm-bindgen-cli --version <the version in Cargo.lock>
crates/web/build.sh
python site/build.py
```

See [Website deployment](DEPLOYMENT.md).

## Android

You need the Android SDK with the NDK version named in `apps/android/app/build.gradle.kts`, and the Rust targets `aarch64-linux-android`, `armv7-linux-androideabi` and `x86_64-linux-android`.

```bash
apps/android/native.sh          # the Rust converter for each processor
cd apps/android
./gradlew assembleRelease       # APKs, in app/build/outputs/apk/release
./gradlew bundleRelease         # AAB for app stores, in app/build/outputs/bundle/release
```

Release builds are signed with the key described in `~/.dropfold/android-signing.properties`:

```
storeFile=/path/to/android-release.p12
storePassword=…
keyAlias=dropfold
keyPassword=…
```

`DROPFOLD_SIGNING` can point to another file. Without one, the build is unsigned.

**Back up the key and this file.** Android accepts an update only if it is signed with the same key. Never add them to the repository.

## iOS

You need a Mac with Xcode, and the Rust targets `aarch64-apple-ios` and `aarch64-apple-ios-sim`. Open `apps/ios/Dropfold.xcodeproj` and choose a simulator. Xcode builds the Rust converter itself.

To run it on your own iPhone, choose your team under **Signing & Capabilities**. A free Apple account is enough; the app then works for 7 days. TestFlight, the App Store and longer installs need the paid Apple Developer Program.

The app encrypts its connection to other devices with its own library. Before the first App Store upload, answer Apple's export compliance questions again and check `ITSAppUsesNonExemptEncryption` in `Info.plist`.

## Signing the desktop apps

- **Mac:** builds are signed ad hoc, so people confirm the first launch once. Removing that step needs a *Developer ID* certificate from the paid Apple Developer Program and notarisation.
- **Windows:** the installer is unsigned, so SmartScreen warns. Removing that needs a code-signing certificate.

## Release checklist

1. Set the version in `Cargo.toml` (and `apps/ios/App.xcconfig`), and add a section to `CHANGELOG.md` and `docs/release-notes.md`.
2. Run `cargo test --workspace` and `cargo clippy --workspace --all-targets -- -D warnings`.
3. Push a tag such as `v3.0.0`. The *Desktop apps* workflow tests, packages and tries the apps on each system, then creates a **draft** release.
4. Build the Android APK, add it to the draft as `Dropfold-Android.apk`, and add its checksum to `SHA256SUMS.txt`.
5. Install the packages and check the first launch, a conversion and the upgrade from the last version.
6. Publish the release, then push the website changes. The download buttons use `releases/latest/download/…`, so the file names must stay the same.
