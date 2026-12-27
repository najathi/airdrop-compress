# Installing Dropfold

| System | Needs | Download |
|---|---|---|
| **Mac** | macOS 12 Monterey or later, Apple silicon or Intel | `Dropfold-macOS-universal.dmg` |
| **Windows** | Windows 10 or 11, 64-bit | `Dropfold-Windows-x64-Setup.exe`, or the portable `.zip` |
| **Linux** | 64-bit Intel or AMD, with a graphics driver that supports Vulkan. Tested on Ubuntu 24.04 | `Dropfold-Linux-x64.deb` or `.tar.gz` |
| **Android** | Android 10 or later | `Dropfold-Android.apk` |
| **iPhone, iPad, anything else** | A current browser | [The web app](https://najathi.github.io/airdrop-compress/app/) |

All files are on the [latest release](https://github.com/najathi/airdrop-compress/releases/latest). `SHA256SUMS.txt` there lists their checksums.

The apps aren't signed with a paid Apple or Microsoft certificate yet, so your system warns you the first time. The steps below show how to continue.

## Mac

1. Open the `.dmg` and drag **Dropfold** onto **Applications**.
2. Open Dropfold from your Applications folder.
3. Click **Allow** when macOS asks about your **Desktop** or **Downloads** folder.

### The first launch

**macOS 15 Sequoia and later**

1. Open the app. macOS says *"Dropfold" Not Opened*. Click **Done**, not *Move to Trash*.
2. Open **System Settings → Privacy & Security**, scroll down to **Security**, and click **Open Anyway**.
3. Click **Open Anyway** again, then enter your password or use Touch ID.

**macOS 12–14:** in Applications, right-click Dropfold, choose **Open**, then click **Open**.

**With Terminal instead:** this removes the "downloaded from the internet" mark from this one app. Only do this for apps you trust.

```bash
xattr -dr com.apple.quarantine /Applications/Dropfold.app
```

If you clicked *Don't Allow* for the folder, open **System Settings → Privacy & Security → Files and Folders** and turn it on for Dropfold.

### Coming from AirDrop Compress

Dropfold is the new version of AirDrop Compress.

1. Quit AirDrop Compress from its menu bar icon.
2. Install and open Dropfold.
3. Move AirDrop Compress to the Bin.

Your settings, history, activity, plugins and output folder carry over, because Dropfold uses the same data folder. The two apps never convert at the same time. Dropfold also replaces the old app's login item.

If you used the background service of version 1, remove it first with `launchctl bootout gui/$(id -u)/com.$USER.airdrop-compress` and delete `~/Library/LaunchAgents/com.<your user name>.airdrop-compress.plist`.

## Windows

1. Run the installer. If SmartScreen appears, choose **More info → Run anyway**.
2. Dropfold opens in the system tray, near the clock.
3. Choose the folder to watch under **General**. It starts with your Downloads folder.

The portable version needs no installation: unzip it and run `Dropfold.exe`.

## Linux

```bash
sudo apt install ./Dropfold-Linux-x64.deb
```

On systems without `apt`, unpack the `.tar.gz` and run `dropfold` from it. It needs a graphics driver with Vulkan and glibc 2.35 or newer. On Wayland it runs through XWayland, which most desktops include.

On Ubuntu 22.04 without a graphics card, such as in a virtual machine, the window stays black. Use 24.04 there.

The tray icon uses the StatusNotifier standard. KDE, Xfce, Cinnamon and Ubuntu show it. Plain GNOME needs the *AppIndicator* extension; without it, open the window from your applications.

## Android

1. Open the APK on your phone.
2. Allow your browser or file manager to install apps when Android asks.
3. Choose files in Dropfold, or share them to it from any app.

## iPhone and iPad

The app isn't in the App Store yet. The [web app](https://najathi.github.io/airdrop-compress/app/) works in Safari and converts files on the device. Developers can run the native app from Xcode, see [Building](RELEASING.md#ios).

## Updating

Once a day the desktop app checks GitHub for a new version. You can turn this off in **General**. It never downloads or installs anything by itself: click **Get it**, then install the new version over the old one. Your settings, history and plugins are kept.

## Uninstalling

First choose **About → Uninstall…**. This removes the settings, history, plugins, log and login item, and quits the app. Then remove the app itself: on a Mac move it to the Bin, on Windows use **Settings → Apps**, and on Linux run `sudo apt remove dropfold`.

**Your originals and everything in the output folder are kept.**

| System | Data folder |
|---|---|
| Mac | `~/Library/Application Support/AirDropCompress`, log in `~/Library/Logs/AirDropCompress` |
| Windows | `%LOCALAPPDATA%\Dropfold` |
| Linux | `~/.local/share/dropfold` |

## Command line

The app is also a command-line program:

```bash
dropfold run                        # watch the folder without a window
dropfold scan                       # convert what is in the folder now
dropfold settings                   # show the settings and where they are saved
dropfold devices pair               # add another device on the same network
dropfold plugin validate my-plugin  # check a plugin
```

On a Mac the program is `/Applications/Dropfold.app/Contents/MacOS/Dropfold`. Settings are shared with the app, and only one of them converts files at a time.
