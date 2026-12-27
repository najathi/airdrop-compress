# Privacy

Dropfold converts files on your own device. It has no account, no advertising, no analytics and no server.

## Your files

- **Desktop and phone apps:** files are read, converted and saved on the device. They are never uploaded. If you add your other devices, new results are sent to them directly.
- **Web app:** the converter runs inside your browser. Your files are not sent to the website or anyone else.

## What is stored

- **Desktop:** your settings, a list of recent files with their results, and a fingerprint (SHA-256) of each converted file, so the same file isn't converted twice. Only your user account can read them. **General → History → Clear…** deletes the history, and **About → Uninstall…** deletes everything.
- **If you add devices:** their names, keys and last addresses, and copies of or links to results that still have to be sent. Removing a device deletes its entry.
- **Android and iOS:** your settings. The list of files is gone when the app closes.
- **Web app:** your settings, in this browser only.

## Network use

- **Desktop:** once a day, a request to `api.github.com` for the newest version number. GitHub sees your IP address, as with any website. Turn it off under **General → Check for updates**.
- **Your other devices:** off until you add one under **Devices**. Then Dropfold announces a random-looking id on the local network, looks for your devices and exchanges results and conversion settings with them, encrypted. Your device's name is announced only while you add a device. Nothing goes through the internet or a server.
- **Android and iOS:** nothing else. Android calls the permission for this *internet* access, but the app contacts only your own devices.
- **Website:** hosted on GitHub Pages, which logs visits as described in [GitHub's privacy statement](https://docs.github.com/site-policy/privacy-policies/github-privacy-statement). The site has no cookies, trackers or third-party scripts.

A plugin can use the internet only if you approve that when you turn it on.

## Questions

Email [najathi777@gmail.com](mailto:najathi777@gmail.com?subject=Dropfold%20privacy).
