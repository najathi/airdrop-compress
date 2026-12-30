# Benchmarks: Python, GPUI and Tauri

Measured on 28 December 2026, and reopening the window on 30 December 2026. Apple M1 Pro, 16 GB, macOS 27.2.1, mains power (battery power for reopening). Raw results are in `results/`.

## What was compared
| | Interface | Engine | Build |
|---|---|---|---|
| **Python** | HTML in a WKWebView through pywebview, 6 pages | Python, packed with PyInstaller | AirDrop Compress 2.1.1, the released app |
| **GPUI** | Drawn on the GPU by GPUI 0.3, 7 pages | Rust | Dropfold 3.1.0, the released app |
| **Tauri** | HTML in a WKWebView through Tauri 2.13, 2 pages | The same Rust engine as Dropfold | A twin made for this test, `tauri-app/` |

The old app was already a web view app. So Python against Tauri mostly shows the cost of Python, and Tauri against GPUI mostly shows the cost of the web view.

## Results
| | Python | GPUI | Tauri |
|---|---|---|---|
| Download, one processor type, same compression | 66.1 MB | 6.7 MB | **5.8 MB** |
| Installed, one processor type | 197.7 MB, 416 files | **17.7 MB**, 5 files | 19.7 MB, 5 files |
| Memory, tray only | 145.7 MB | **21.6 MB** | 23.3 MB |
| Memory, window open | 150.1 MB | **64.5 MB** | 96.8 MB |
| Window appears, median (range) | 678 ms (668-727) | **217 ms** (205-228) | 319 ms (288-374) |
| Content appears, median (range) | 755 ms (729-1070) | **273 ms** (260-287) | 753 ms (679-844) |
| Processor time in 10 idle seconds, window open | 0.23 s | under 0.01 s | under 0.01 s |

The released downloads are 80.0 MB (2.1.1, Apple silicon only) and 14.7 MB (3.1.0, Apple silicon and Intel).

| One file, command line, median of 4 | Python | Rust |
|---|---|---|
| JPEG, 16 megapixels, 3.2 MB | 5.29 s, 325 MB peak | 2.26 s, 198 MB peak |
| PNG, 2880 x 1800, 0.5 MB | 2.16 s, 122 MB peak | 0.85 s, 59 MB peak |

Results had the same size from both. This compares the engines. The interface framework has no part in it, and Tauri would score the same as GPUI.

## Reopening the window
Closing the window of a menu bar app can destroy it or only hide it. The GPUI app and the Tauri twin destroy theirs and build a new one. The Python app hides its window. The twin can hide it too, with `--hide-on-close`, and was measured both ways.

| Median (range) | Python, hides | GPUI, closes | Tauri, closes | Tauri, hides |
|---|---|---|---|---|
| Content appears, 1 second after closing | 130 ms (115-285) | 177 ms (141-477) | 178 ms (150-269) | 157 ms (122-360) |
| Content appears, 90 seconds after closing | 162 ms (127-379) | 228 ms (140-332) | 577 ms (342-606) | **154 ms** (116-465) |
| Memory, window never opened | 141.0 MB | **20.1 MB** | 22.7 MB | 22.5 MB |
| Memory, 90 seconds after closing | 165.4 MB (154.6-169.3) | 52.5 MB (52.0-56.2) | **46.2 MB** (42.3-48.5) | 89.9 MB (86.5-94.7) |

- After a pause, a Tauri app that closes its window needs much longer to show content again. After one second it doesn't, probably because the WebKit processes are still running.
- Hiding the window makes Tauri fast again, for about 44 MB more memory.
- GPUI and Tauri use about the same memory in the tray only until the window is opened for the first time. After that, GPUI keeps slightly more than a Tauri app that closes its window.

## How
- Each app had a new profile with the same 100 activity entries and an empty watch folder.
- Start: 7 rounds after one unrecorded round, the order changing each round. "Content" is the first picture of the window with more than 6 colours below the title bar. These are warm starts.
- Memory: physical footprint of the app and every helper process macOS holds it responsible for, 22 seconds after the start, all three side by side. One run, so read differences of a few MB as equal.
- The computer was 17-29% busy with other programs during the runs.
- Reopening: 5 sessions after one unrecorded session, the order changing each session. All four run side by side in the tray. Each opens its window, opens it twice more one second after closing, and once more after at least 90 seconds. The time starts when the probe sends the app the same "reopen" event as a click on its Dock icon. A session in which macOS refuses to picture a window is repeated as a whole. None was.

## Limits
- Looking at a window for the first time takes the probe about 50 ms. The gap between window and content is at least that long for every app, so the gaps of GPUI (56 ms) and Python (77 ms) don't show that their windows were blank. Tauri's (434 ms) does.
- One computer and one operating system. Windows and Linux were not measured.
- The Tauri twin has two pages, not seven, which favours Tauri in size and start.
- The twin asks for its data after the page loads. A tuned Tauri app could show content sooner.
- The Python window is larger: 1040 x 720 against 760 x 640.
- Reopening was measured on battery power, so don't compare its times with the start times above. Single times varied a lot: read small differences as equal.
- `reopen.json` also holds the first opening from the tray. The two Tauri variants run the same code there, yet gave 894 and 574 ms. The hiding one mostly ran right after the other, so the order affects that figure.
- Not measured: GPU use, scrolling frame rate, first start after a reboot.

## Correction
The performance page of Dropfold used to give 85 MB against 13 MB for idle memory. That counted only the main process, and the two apps had run for very different times. Counted fully, it is 145.7 MB against 21.6 MB.

## Platforms
| | Framework supports | Our app is released for |
|---|---|---|
| pywebview | macOS, Windows, Linux | macOS on Apple silicon |
| GPUI | macOS, Windows, Linux | macOS, Windows, Linux. CI opens the packaged app on each |
| Tauri 2 | macOS, Windows, Linux, Android, iOS | Only the test twin, on macOS |

## Repeat it
On a Mac with Apple silicon, Xcode's command line tools, Rust and ffmpeg:

```
./setup.sh                downloads the two released apps and builds the Tauri twin
python3 run.py start      window and content times
python3 run.py reopen     opening the window again, and memory after closing it
python3 run.py idle       memory and processor time
python3 run.py convert    converting one file
python3 run.py sizes      download and installed size
```

The terminal needs permission for screen recording, because `probe` looks at the app windows to see when they appear. It looks at no other window. `run.py reopen` also needs permission for accessibility, to press the close button of those windows, and the screen must stay on. Every app runs with a temporary profile. Each run replaces its file in `results/`.
