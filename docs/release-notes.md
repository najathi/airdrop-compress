AirDrop Compress is now **Dropfold**, rewritten from scratch in Rust.

- Runs on macOS, Windows and Linux.
- Click the icon in the menu bar or tray for a small panel with everything you need often. The full window has every setting.
- Much smaller and lighter, and photos convert faster. See `docs/PERFORMANCE.md` for the measurements.
- Every conversion runs in its own process, so a damaged file can't stop the app. On macOS that process is sandboxed.

**Upgrading from AirDrop Compress on a Mac:** install Dropfold, quit AirDrop Compress and move it to the Bin. Your settings, history, plugins and output folder carry over.

**Good to know**

- The apps aren't signed with a paid certificate yet, so macOS and Windows warn you the first time. The disk image explains how to open it.
- Plugins work on macOS only and now need Python 3.9 or newer on your Mac.
- `.doc`, `.rtf`, `.odt` and `.webarchive` files convert on macOS only.
