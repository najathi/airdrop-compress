# Frequently asked questions

### Is Dropfold free?
Yes. It's free and open source under the MIT licence.

### Does it change or delete my original files?
No. Originals are only ever read. Results are saved as new files in the output folder, and existing files there are never overwritten.

### Does it upload my files anywhere?
No. Everything is processed on your own device, also in the web app. Files go to another device only if you [add it](USER_GUIDE.md#your-other-devices), and then directly, over your own network. The only request to the internet is the desktop app's daily update check on GitHub, which you can turn off in **General**. See [Privacy](PRIVACY.md).

### What does it run on?
macOS 12 or later, Windows 10 and 11, Linux, and Android 10 or later. On an iPhone or iPad, use the [web app](https://najathi.github.io/airdrop-compress/app/). See [Installing](INSTALL.md).

### What happened to AirDrop Compress?
It became Dropfold in version 3. Your settings, history and plugins carry over. See [Coming from AirDrop Compress](INSTALL.md#coming-from-airdrop-compress).

### Is everything the same on every system?
The converters are. Three things work only on a Mac, because they use parts of macOS: plugins, `.doc`/`.rtf`/`.odt`/web archive files, and recognising AirDrop files.

### Do my devices sync?
They can. Add your other computers and phones under **Devices**, and new results and conversion settings are shared between them. It works on your own network, without an account or a server. See [Your other devices](USER_GUIDE.md#your-other-devices).

### Why does my computer warn me about the app?
The apps aren't signed with a paid certificate yet. You confirm once. See [Installing](INSTALL.md).

### Does it only work with AirDrop?
On a Mac it converts only AirDrop files by default. Turn off **Only AirDrop files** to convert everything that arrives in the folder. On Windows and Linux it converts every new file. You can also drop any file on the window.

### Where do the converted files go?
To an `airdrop-compress` folder inside the watched folder, unless you choose another one in **General → Results**. See [Where converted files go](USER_GUIDE.md#where-converted-files-go).

### Which format should I choose: WebP, AVIF or JPEG?
WebP for general web use, AVIF for the smallest photos where it's supported, and JPEG when compatibility matters most. **Auto** picks the smallest for each image. The **Compare formats** tool shows the difference for your own images. See [Formats](FORMATS.md#choosing-a-format).

### Will compression reduce the quality?
WebP, AVIF and JPEG are lossy formats, but at the default quality settings the difference is very hard to see in photos, while files get much smaller. You can raise the quality, or use lossless WebP for PNG graphics.

### How much space will I save?
It depends on the image. Photos from an iPhone usually shrink by about 60–75% at the default settings. Screenshots, documents and already-compressed JPEGs save less. Activity shows the real numbers.

### Does it keep the date and location of my photos?
By default it keeps all photo details. Choose **Remove location** to drop GPS, or **Remove all** to drop all metadata, under Images → Photo details.

### What happens if I receive the same photo twice?
It's converted once. The app recognises files by their content, not their name.

### What if two different files have the same name?
The second result gets a number: `IMG_1286.webp`, then `IMG_1286-1.webp`.

### Can it convert Pages, Numbers or Keynote files?
Not yet. Export them to PDF, Word or Excel first, or build a plugin.

### Can it read text from scanned PDFs?
Not built in. Scanned PDFs contain images rather than text and are skipped. An OCR plugin could add this.

### Does it keep running after I restart my Mac?
Yes, if **Open at login** is on (the default). It starts in the menu bar or system tray when you log in.

### How do I stop it?
Click the icon and choose **Pause** to stop processing, or **Quit** to close the app.

### Can I run it without a window?
Yes. See [Command line](INSTALL.md#command-line).

### Are plugins safe?
Plugins run in a macOS sandbox: they can only read the file they're converting and write their own results. They have no internet access and can't run other programs unless you approve that, and they can't read your clipboard or your other files. They stay off until you approve them. See the [Plugin guide](PLUGINS.md#security-model).

### Can you build a custom version for my business?
Yes. Email [najathi777@gmail.com](mailto:najathi777@gmail.com?subject=Custom%20solution%20request%20-%20Dropfold) and describe what you need.

### How do I report a bug or ask for a feature?
Open an issue on [GitHub](https://github.com/najathi/airdrop-compress/issues/new/choose). Report security problems privately as described in [SECURITY.md](../SECURITY.md).
