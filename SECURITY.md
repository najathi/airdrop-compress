# Security policy

## Reporting a vulnerability

**Please don't open a public issue for security problems.**

Report them privately through [GitHub's private vulnerability reporting](https://github.com/najathi/airdrop-compress/security/advisories/new), or by email to **najathi777@gmail.com** with the subject `SECURITY: Dropfold`.

Please include the affected version, steps to reproduce, and the impact you expect. I aim to acknowledge reports within a few working days and to fix confirmed issues as quickly as possible. You'll be credited in the release notes unless you prefer not to be.

## Supported versions

| Version | Supported |
|---|---|
| 3.x | Yes |
| 2.x (AirDrop Compress) and older | No. Update to version 3 |

## Security model

Dropfold converts files that other people send you, so it treats every file as **untrusted**.

| Risk | Protection |
|---|---|
| Harmful files that exploit a parser | The converters are written in Rust, which prevents most memory errors. On the desktop each file is converted in its **own process**, stopped after 5 minutes. On macOS that process is **sandboxed**: it can read only the file and system libraries, write only to a private folder, and has no network, no other programs and no access to other apps. On Android and iOS the system's app sandbox applies, and in a browser the page's. |
| Zip bombs and huge images | Archives are checked before unpacking (300 MB unpacked, 5,000 files, compression ratio). Images above about 178 megapixels are refused. Documents have a size limit (100 MB by default). |
| Links planted in the watched folder | Links are never followed. |
| Overwriting or deleting files | Originals are opened for reading only. Results get unique names and never replace a file. |
| Results that open without a warning | On macOS, results keep the "downloaded" mark of the original. |
| Harmful plugins | Plugins run on macOS only, are off until approved, and approval is tied to a SHA-256 hash of their files. They run in the same sandbox, with network or program access only if you approve it. Results must have a declared type, and types that can run code are refused. |
| Command injection | Other programs are started with fixed paths and argument lists, never through a shell. |
| Updates | The check uses HTTPS, accepts only a plain version number, and opens only links to this repository. Nothing is downloaded or installed automatically. |
| Other users of the computer | Settings, history and log are readable only by your user account on macOS and Linux, and are in your user profile on Windows. |
| The web app | It is static, loads nothing from other sites, and has a content security policy. Files are never sent anywhere. |
| Strangers on the network | Dropfold doesn't listen on the network until you add a device. Connections are encrypted (Noise XX), and each device accepts only the keys of devices you paired. Pairing needs the same six digits on both screens, confirmed by you, and gives an attacker one guess in a million. |
| A paired device that is taken over | It can send results and conversion settings, not change folders, plugins or existing files. File types that can run code are neither sent nor accepted, names are cleaned, and on a Mac received files are marked as downloaded. |
| Android | The app asks for no access to files. The network permission is used only for your own devices. Shared files must come through another app's content provider. |

### Known limits

- **Windows and Linux have no sandbox yet.** Each file has its own process there, but that process has your user account's rights. For this reason plugins are off on both.
- The desktop apps aren't signed with a paid certificate, so your system can't verify who made them. Compare the download with `SHA256SUMS.txt` on the release page.
- `sandbox-exec` is deprecated by Apple, though macOS itself still relies on it. If it is missing, conversions fail instead of running without it.
- Some of the image and document libraries are young. The separate process exists for this reason.

## Recommendations for users

- Set **AirDrop → Contacts Only** if you don't need to receive from strangers.
- Only install plugins from people you trust, and read the permissions before approving.
- Keep the app up to date. The update check tells you when there's a new version.
