# Performance

Version 2.1.1 (AirDrop Compress, written in Python) against version 3.0.0 (Dropfold, written in Rust), measured on 27 December 2026. The download sizes and the idle memory are those of version 3.1.0, which adds sharing between devices.

## Size

| | 2.1.1 | 3 |
|---|---|---|
| Mac download | 80.0 MB, Apple silicon only | 14.7 MB, Apple silicon and Intel |
| Mac app for one processor type (3.0.0) | 189 MB, 416 files | 16 MB, 5 files |

The other version 3 downloads:

| Download | Size |
|---|---|
| Windows installer | 9.3 MB |
| Linux `.deb` | 11.4 MB |
| Android, all processor types | 22.0 MB |
| Web app, compressed, on the first visit | 4.1 MB |

## Memory and start

| | 2.1.1 | 3 |
|---|---|---|
| Idle in the menu bar (3.1.0) | 146 MB | 22 MB |
| Window open (3.1.0) | 150 MB | 64 MB |
| Starting the command line (3.0.0) | 0.17 s | under 0.01 s |

## Opening the window again

Measured with version 3.1.0. The time runs until the window shows its content.

| | 2.1.1 | 3 |
|---|---|---|
| 1 second after closing it | 130 ms | 177 ms |
| 90 seconds after closing it | 162 ms | 228 ms |
| Memory, 90 seconds after closing it | 165 MB | 53 MB |

Version 2.1.1 is faster here because it only hides its window. Version 3 closes it and builds a new one, which uses less memory. The 22 MB above hold until the window is opened for the first time.

[The benchmarks](https://github.com/najathi/dropfold/tree/main/benchmarks) compare both with the same app in Tauri, and hold the test code and raw results.

## Notes on memory

An earlier version of this page gave 85 MB and 13 MB for idle memory. That counted only the main process. Version 2.1.1 shows its window in a web view, which macOS runs in separate processes, and they are now included.

Version 3.0.0 used 0.01 seconds of processor time in 20 idle seconds.

## Converting one file

From starting the command line to the finished result. Both versions wait about 0.6 seconds first, to be sure the file has fully arrived.

| File | 2.1.1 | 3.0.0 | Result, 2.1.1 | Result, 3.0.0 |
|---|---|---|---|---|
| JPEG photo, 2.1 MB, 16 megapixels | 2.97 s, 264 MB | 1.20 s, 153 MB | 214 KB | 214 KB |
| HEIC photo, 1.1 MB | 3.05 s, 315 MB | 1.14 s, 243 MB | 177 KB | 177 KB |
| PNG graphic, 4.4 MB | 2.26 s, 101 MB | 0.88 s, 48 MB | 44 KB | 44 KB |
| Word document | 3.16 s, 151 MB | 0.72 s, 11 MB | 2 KB | 2 KB |
| RTF document | 3.22 s, 149 MB | 0.83 s, 10 MB | 2 KB | 2 KB |

Images became WebP at quality 80. The memory is the peak of the largest process.

## How it was measured

- One Mac with Apple silicon, both apps in their packaged release form, in turn, three runs each, except for idle memory. The tables show the middle value.
- Time and peak memory: `/usr/bin/time -l <app> scan`, with one file in an empty folder and a new profile.
- Idle memory: the *physical footprint* that macOS reports (`footprint`), added up for the app and every helper process that macOS holds it responsible for. Activity Monitor lists those processes separately. Measured once on 28 December 2026, 22 seconds after both apps started, each with a new profile and 100 entries in its activity list.
- Opening the window again: 5 rounds on 30 December 2026, on battery power, on an Apple M1 Pro. Single times varied: 127 to 379 ms for 2.1.1 and 140 to 332 ms for version 3 after 90 seconds.

To repeat it with your own files:

```bash
mkdir -p /tmp/perf/in && cp photo.jpg /tmp/perf/in/
DROPFOLD_HOME=/tmp/perf/home DROPFOLD_WATCH=/tmp/perf/in \
  /usr/bin/time -l /Applications/Dropfold.app/Contents/MacOS/dropfold scan
```

Your results depend on your computer and files.
