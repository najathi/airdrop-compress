<p align="center">
  <img src="site/assets/img/apple-touch-icon.png" width="96" height="96" alt="Dropfold icon">
</p>

<h1 align="center">Dropfold</h1>

<p align="center">
  <b>Photos arrive big. Dropfold makes them small.</b><br>
  New photos become WebP, AVIF or JPEG. Documents become Markdown. Originals are never touched, and nothing is uploaded.
</p>

<p align="center">
  <a href="https://najathi.github.io/airdrop-compress/#download"><b>Download</b></a> ·
  <a href="https://najathi.github.io/airdrop-compress/app/">Web app</a> ·
  <a href="https://najathi.github.io/airdrop-compress/docs/">Documentation</a> ·
  <a href="CHANGELOG.md">What's new</a>
</p>

<p align="center">
  <img src="site/assets/img/window-light.webp" width="720" alt="The Dropfold window with converted photos and documents">
</p>

Dropfold was called **AirDrop Compress** before version 3. [How to move over](docs/INSTALL.md#coming-from-airdrop-compress).

## What it does

- **Watches a folder** from the menu bar or system tray, and converts what arrives.
- **Images** (HEIC, JPEG, PNG, TIFF, GIF, BMP, WebP, AVIF) become WebP, AVIF or JPEG, with control over quality, target size, dimensions, metadata, colour and names.
- **Documents** (PDF, Word, PowerPoint, Excel, HTML, EPUB, CSV, text, code and more) become Markdown.
- **Your devices** share new results and settings over your own network, encrypted, without a server or account.
- **Plugins** add other types, in a sandbox (macOS).

| | Mac | Windows | Linux | Android | iPhone, iPad | Browser |
|---|---|---|---|---|---|---|
| Convert files you choose | Yes | Yes | Yes | Yes | Xcode only | Yes |
| Watch a folder, tray icon | Yes | Yes | Yes | | | |
| Share from other apps | | | | Yes | Open in… | |
| Share results with your devices | Yes | Yes | Yes | Yes | Xcode only | |
| DOC, RTF, ODT; plugins; sandboxed worker | Yes | | | | | |

## Install

Get the file for your system from the [latest release](https://github.com/najathi/airdrop-compress/releases/latest) and follow the **[install guide](docs/INSTALL.md)**. The apps aren't signed with a paid certificate yet, so your system asks you to confirm the first time.

## Documentation

| For users | For developers |
|---|---|
| [Install](docs/INSTALL.md) | [Contributing](CONTRIBUTING.md) |
| [User guide](docs/USER_GUIDE.md) | [Architecture](docs/ARCHITECTURE.md) |
| [Formats and options](docs/FORMATS.md) | [Plugin guide](docs/PLUGINS.md) |
| [Troubleshooting](docs/TROUBLESHOOTING.md) | [Building and releasing](docs/RELEASING.md) |
| [FAQ](docs/FAQ.md) | [Website deployment](docs/DEPLOYMENT.md) |
| [Privacy](docs/PRIVACY.md) | [Performance](docs/PERFORMANCE.md) · [Security](SECURITY.md) |

## Quick start for developers

```bash
git clone https://github.com/najathi/airdrop-compress.git && cd airdrop-compress
cargo test --workspace
DROPFOLD_HOME=/tmp/dropfold DROPFOLD_WATCH=/tmp/dropfold-inbox cargo run -p dropfold
```

## Support

- Questions and bugs: [GitHub Issues](https://github.com/najathi/airdrop-compress/issues/new/choose)
- Security problems: report privately, see [SECURITY.md](SECURITY.md)
- **Need a custom solution, integration or business deployment?** [Email Najathi](mailto:najathi777@gmail.com?subject=Business%20inquiry%20-%20Dropfold)

Built by **Najathi**: [GitHub](https://github.com/najathi) · [LinkedIn](https://www.linkedin.com/in/najathi/) · [Stack Overflow](https://stackoverflow.com/users/9181204/najathi)

## License

[MIT](LICENSE)
