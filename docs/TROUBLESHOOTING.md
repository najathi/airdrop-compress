# Troubleshooting

Start with **Activity** in the window. Every file is listed with what happened to it, and a message at the top explains problems that need your attention.

## Nothing happens when a file arrives

1. **Is the app running?** Look for its icon in the menu bar or system tray. If it isn't there, open Dropfold.
2. **Is it paused?** Click the icon and choose **Resume**.
3. **Is it watching the right folder?** Check **General → Watched folder**. AirDrop saves to `~/Downloads` on a Mac.
4. **Is there a message?**
   - *Needs permission to read…*: on a Mac, allow Dropfold under **System Settings → Privacy & Security → Files and Folders**. It continues by itself.
   - *Another copy is already converting files*: AirDrop Compress or the command line is running too. Quit the other one.
5. **Was the file skipped?** Activity shows the reason.

## The tray icon is missing

- **Windows:** click the arrow near the clock. Drag the icon to the taskbar to keep it visible.
- **Linux:** plain GNOME hides tray icons. Install the *AppIndicator* extension, or open the window from your applications.

## A file was skipped

| Message | What it means / what to do |
|---|---|
| Downloaded by Chrome (or another app), not AirDrop | **Only AirDrop files** is on. Turn it off in General, or drop the file on the window to convert it anyway. |
| Already converted to … | The same file (same content) was converted before. Delete the earlier result or use **General → History → Clear…** to convert it again. |
| No converter for .xyz files | The type isn't supported. See [Formats](FORMATS.md), or install a plugin. |
| The file is empty | The file has no content. |
| Removed before it could be converted | The file was moved or deleted (for example by a Folder Action) before it finished arriving. |
| Larger than 100 MB | Raise **Documents → Largest document**. |
| Expands to … MB when unpacked - skipped for safety | The archive or Office file would expand to an unsafe size. |
| No text found - a scanned or image-only document? | The PDF contains pictures of text, not text. |
| The original … is already smaller than the … result | **Skip if the result is larger** is on, and the original is already well compressed. |

## A file failed

| Message | What to do |
|---|---|
| Not a valid image, or the file is damaged | The file isn't really an image of that type, or it's corrupt. Try sending it again. |
| The image is incomplete or damaged | The transfer was probably cut off. Send it again. |
| The image is too large to process safely | The image is over about 178 megapixels. |
| This file couldn't be read as a document | The document is damaged, password-protected, or not what its extension says. |
| Took longer than 5 minutes to convert and was stopped | Very large or complex document. Try splitting it. |
| The converter stopped - the file may be damaged | The file made the converter crash. The app itself isn't affected. |

## Images look wrong

- **Colours look duller in some apps:** turn on **Convert to sRGB** (**Images → Colour profile**).
- **Files are too big:** lower the quality, set a **Longest edge**, try **AVIF**, or set a **Target file size**. Use **Compare formats** to see the effect.
- **Text in screenshots looks blurry:** turn on **Lossless PNG graphics**.
- **The output is larger than the original:** this can happen with JPEGs that are already highly compressed. Turn on **Skip if the result is larger**.

## The app doesn't start at login

Check that **General → Open at login** is on. On a Mac, also check **System Settings → General → Login Items & Extensions**.

## My computer refuses to open the app

See [Installing](INSTALL.md). If macOS says the app is *damaged*, download it again, or run:

```bash
xattr -dr com.apple.quarantine /Applications/Dropfold.app
```

## The window doesn't open on Linux or in a virtual machine

Dropfold draws with the graphics card and needs a Vulkan driver. Install `mesa-vulkan-drivers`, or use the [command line](INSTALL.md#command-line).

## My devices don't find each other

- Open **Devices → Add a device** on **both** at the same time.
- Both must be on the same network. Guest and office Wi-Fi often keeps devices apart, and so do some VPNs.
- **Enter the address** that the other device shows. Some networks block only the search.
- **Mac:** allow Dropfold under **System Settings → Privacy & Security → Local Network**. If the firewall is on, allow incoming connections too.
- **Windows:** allow Dropfold in the firewall for private networks, and set your Wi-Fi to *Private*.
- **Linux:** open TCP port 47653 and UDP port 5353 if you have a firewall.
- **Android 17 or later:** allow *Nearby devices* under **Settings → Apps → Dropfold → Permissions**.
- **Phones** connect only while Dropfold is open on the screen.

## Plugins

- **Its files changed:** you updated the plugin, or something else changed it. Turn it on again to approve it.
- **Python is missing:** plugins need Python 3.9 or newer on your Mac, from [python.org](https://www.python.org/downloads/macos/), Homebrew or Apple's Command Line Tools.
- **Windows and Linux:** plugins don't run there, because there is no sandbox for them yet.

## Logs and reporting a problem

- Open the log from **About**. It is in the [data folder](INSTALL.md#uninstalling).
- Report bugs on [GitHub Issues](https://github.com/najathi/airdrop-compress/issues/new/choose). Include your system and its version, the app version (in About), and the relevant lines from the log. **Remove any file names you don't want to share.**
- For security problems, follow [SECURITY.md](../SECURITY.md) instead of opening a public issue.
