# User guide

This guide is about the desktop app. The [web app](https://najathi.github.io/airdrop-compress/app/) and the phone apps convert the files you give them; they don't watch a folder.

## How automatic conversion works

1. **A file arrives.** On a Mac, AirDrop saves files to `~/Downloads`. If you have a `~/Desktop/AirDrop` folder, Dropfold watches that one instead. On Windows and Linux it watches your Downloads folder. You can choose any other folder.
2. **Dropfold waits until the file is complete,** so it never reads half a file.
3. **On a Mac it checks where the file came from.** Files that a browser or another app downloaded are skipped, so only AirDrop files are converted. You can turn this off. Windows and Linux don't record this, so every new file is converted.
4. **It checks for repeats.** The same file is never converted twice, even under a different name.
5. **It converts the file:** images to WebP, AVIF or JPEG, and documents to Markdown.
6. **It saves the result** in the output folder. One notification sums up each batch.

Only files that arrive **while the app is running** are converted. For the others, use **General → Files already in the folder**.

**Your originals are never changed, moved or deleted.**

## The panel

Click the Dropfold icon in the menu bar (Mac) or system tray (Windows, Linux). A small panel shows what the app is doing, today's savings and the latest files. From there you can pause, convert files by hand, open the results, or open the full window.

The icon is faded while Dropfold is paused or needs your attention. Closing the window doesn't stop the app. **Quit** does.

## The window

- **Activity** lists every file with its result: *Done* with the space saved, *Skipped* or *Failed* with the reason. Drop files on it, or click to choose some, to convert them now.
- **Images**, **Documents** and **General** hold the settings.
- **Devices** connects your other computers and phones. See [Your other devices](#your-other-devices).
- **Plugins** adds file types, on a Mac. See the [Plugin guide](PLUGINS.md).
- **About** has the version, the update check, the log and **Uninstall…**.

## Where converted files go

By default, results go to a folder called **`airdrop-compress`** inside the watched folder. It keeps the name from before version 3, so nothing moves when you update.

To change it, go to **General → Results** and enter:

- **a folder name** (for example `Web Images`), created inside the watched folder; or
- **a full path** (for example `~/Pictures/Web` or `/Volumes/Work/Inbox`).

The output folder can't be the watched folder itself, because results would be picked up and converted again.

**File names:** the result keeps the original name with a new extension (`IMG_1286.HEIC` → `IMG_1286.webp`). If that name is taken, a number is added (`IMG_1286-1.webp`); existing files are never overwritten. Very long names are shortened to fit the system's limit. With **Web-friendly names** on, image names become lowercase and hyphenated (`img-1286.webp`).

## Settings

Settings are saved at once. The file is `settings.json` in the [data folder](INSTALL.md#uninstalling). Each page has a **Reset** button.

### Images

| Setting | Default | What it does |
|---|---|---|
| Convert images | On | Turn image conversion off entirely. |
| Format | WebP | **Auto**, **WebP**, **AVIF** or **JPEG**. See [Formats](FORMATS.md). |
| Quality | WebP 80, AVIF 60, JPEG 82 | 1–100 for each format. |
| Effort | Balanced | Fast, Balanced or Smallest (slowest). |
| Longest edge | Original | Limit the size, for example 1920 px. |
| Target file size | Off | Fit each image under a size, such as 200 KB. |
| Smaller copies | None | Extra copies such as `photo-800w.webp`. |
| Lossless PNG graphics | Off | Exact WebP copies of screenshots and logos. |
| Progressive JPEG | On | JPEGs load blurry first, then sharpen. |
| Skip if the result is larger | Off | Keep well-compressed originals as they are. |
| Photo details | Keep | Keep, Remove location, or Remove all. |
| Colour profile | Keep | Keep it, or convert to sRGB. |
| Web-friendly names | Off | `IMG_1286 Beach.HEIC` becomes `img-1286-beach.webp`. |
| Also save a JPEG | Off | Adds a `.jpg` next to WebP and AVIF results. |

**Compare formats** shows how big one of your images would be in each format. Nothing is saved.

### Documents

| Setting | Default | What it does |
|---|---|---|
| Convert documents | On | Turn document conversion off entirely. |
| Largest document | 100 MB | Bigger files are skipped. |

### General

| Setting | Default | What it does |
|---|---|---|
| Watched folder | Automatic | Choose any folder. |
| Results | `airdrop-compress` | See [Where converted files go](#where-converted-files-go). |
| Only AirDrop files | On | Mac only. Skips what browsers and apps download. |
| Notifications | On | One for each batch. |
| Open at login | On | Starts quietly, without a window. |
| Files at the same time | 2 | More is faster but uses more memory. |
| Check for updates | On | Once a day, on GitHub. |

- **Files already in the folder** converts what is there now.
- **History → Clear…** forgets which files were converted, so they can be converted again.

## Your other devices

What Dropfold converts on one device can appear on the others. This works between Macs, Windows and Linux computers and Android phones on the same network.

**To add a device:**

1. Open **Devices** in Dropfold on both, and choose **Add a device**.
2. Choose **Pair** next to the other device's name on one of them. If it isn't listed, enter the address that the other device shows.
3. Both show a six-digit number. If the numbers are the same, choose **Yes, pair** on both.

**Then:**

- **New results** go to the results folder of the other devices, or `Download/Dropfold` on a phone. Originals stay where they are. Files from before pairing aren't sent.
- **Image and document settings** are the same everywhere; the latest change wins. Folders, notifications and plugins stay separate.
- A device that is off or away gets its files the next time both are on the same network, up to 30 days later. Phones connect only while Dropfold is open.
- Deleting a file on one device doesn't delete it on another.

Two switches under **Devices** turn off either part. **Remove…** ends the connection; the files stay. The browser version can't connect to other devices.

On a computer without a window, use `dropfold devices pair`.

## Pausing

While Dropfold is paused, new files wait in the folder and are **not** converted when you resume. Use **Files already in the folder** for those.

## Privacy

Files are converted on your computer, and go only to devices that you add. See [Privacy](PRIVACY.md).
