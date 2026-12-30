"""Benchmarks the three builds from the outside, under the same conditions.

    python3 run.py start  [runs]     window and content times, apps interleaved
    python3 run.py reopen [sessions] the same for opening the window from the tray again, and memory after closing it
    python3 run.py idle   [seconds]  memory and processor time, tray only and with the window open
    python3 run.py convert [runs]    time and peak memory for one file, command line, Python and Rust engines
    python3 run.py shots             a picture of each window, to check that they show the same
    python3 run.py sizes             download and installed size

Every app gets a new profile, the same 100 activity entries and an empty watch folder.
Results are added to results/<name>.json with the conditions they were measured under.
"""
import json, os, re, shutil, signal, statistics, subprocess, sys, tempfile, time
from pathlib import Path

HERE = Path(__file__).parent
APPS = Path(os.environ.get("BENCH_APPS", HERE / "apps"))  # holds app-old, app-new and app-tauri
BUILDS = {
    "python": (APPS / "app-old/AirDrop Compress.app", "AirDrop Compress"),
    "gpui": (APPS / "app-new/Dropfold.app", "dropfold"),
    "tauri": (APPS / "app-tauri/Dropfold Tauri.app", "dropfold-tauri"),
}
MAX_BUSY = 25  # percent
PAUSE = 90  # seconds between closing a window and opening it again


def output(*command):
    return subprocess.run(command, capture_output=True, text=True).stdout


def profile(root: Path):
    """A profile that can't touch the real one: no login item, updates or notifications."""
    home, watch = root / "home", root / "watch"
    home.mkdir(parents=True), watch.mkdir()
    (home / "settings.json").write_text(json.dumps({"version": 1, "general": {
        "watch_folder": str(watch), "launch_at_login": False, "check_for_updates": False, "notifications": False}}))
    now = time.time()
    items = [{"id": i, "name": f"photo-{i:03}.jpg", "kind": "image", "status": "done", "message": "", "before": 2_400_000 + i * 1000,
              "after": 310_000 + i * 100, "outputs": [f"photo-{i:03}.webp"], "processor": "images",
              "started": now - i * 60, "finished": now - i * 60 + 1} for i in range(100)]
    day = {"files": 100, "failed": 0, "before": sum(i["before"] for i in items), "after": sum(i["after"] for i in items)}
    (home / "activity.json").write_text(json.dumps({"items": items, "days": {time.strftime("%Y-%m-%d"): day}}))
    return {**os.environ, "DROPFOLD_HOME": str(home), "AIRDROP_COMPRESS_HOME": str(home),
            "DROPFOLD_WATCH": str(watch), "AIRDROP_DIR": str(watch)}


def executable(build):
    app, name = BUILDS[build]
    return str(app / "Contents/MacOS" / name)


def busy():
    """Percent of all processor time in use during one second."""
    return 100 - float(re.findall(r"([\d.]+)% idle", output("top", "-l", "2", "-n", "0", "-s", "1"))[-1])


def quiet():
    """Waits until the computer has little else to do; a busy one gives useless numbers."""
    for _ in range(15):
        if (now := busy()) < MAX_BUSY:
            return now
        time.sleep(2)
    sys.exit(f"The computer is too busy to measure ({now:.0f}% in use).")


def stop(pid):
    """At once: the profile is thrown away, and the apps take seconds to quit when asked."""
    os.kill(pid, signal.SIGKILL)
    while output("ps", "-o", "stat=", "-p", str(pid)).strip()[:1] not in ("", "Z"):
        time.sleep(0.05)


def family(pid):
    return [(int(p), n) for p, n in (l.split(" ", 1) for l in output(HERE / "probe", "family", str(pid)).splitlines())]


def footprint(pid):
    found = re.search(r"phys_footprint: (\d+) B", output("/usr/bin/footprint", "-f", "bytes", str(pid)))
    return int(found[1]) if found else None


def processor_seconds(pid):
    total = 0.0
    for part in output("ps", "-o", "time=", "-p", str(pid)).strip().split(":"):
        total = total * 60 + float(part or 0)
    return total


def start(runs):
    results = {b: [] for b in BUILDS}
    for number in range(runs + 1):
        for build in list(BUILDS)[number % 3:] + list(BUILDS)[:number % 3]:
            with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as root:
                done = subprocess.run([HERE / "probe", "start", "15", executable(build)], env=profile(Path(root)), capture_output=True, text=True)
                result = json.loads(done.stdout)
                stop(result.pop("pid"))
            # The first round only fills the system's file cache.
            if number:
                results[build].append(result)
            time.sleep(0.5)
    return results


def reopen(sessions):
    """Every session starts all apps in the tray, side by side. Then each opens its window for the first time,
    twice again a second after closing, and once more after a pause, when macOS has ended unused helpers.
    Tauri runs twice: as built, and hiding its window instead of closing it."""
    builds = {**{b: (executable(b), []) for b in BUILDS}, "tauri-hide": (executable("tauri"), ["--hide-on-close"])}
    results = {b: {"first": [], "soon": [], "after_pause": [], "never_opened": [], "closed": []} for b in builds}
    discarded = []

    def probe(*arguments):
        done = subprocess.run([HERE / "probe", *map(str, arguments)], capture_output=True, text=True)
        if done.returncode:
            raise RuntimeError(f"probe {arguments}: {done.stdout} {done.stderr}")
        return done.stdout

    def memory(pid):
        group = [(footprint(p), n) for p, n in family(pid)]
        return {"bytes": sum(b or 0 for b, _ in group), "unreadable": sum(b is None for b, _ in group), "processes": [n for _, n in group]}

    def measure(session):
        found = {b: {kind: [] for kind in results[b]} for b in builds}
        turn = session % len(builds)
        order = list(builds)[turn:] + list(builds)[:turn]
        with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as root:
            running = {}
            try:
                for build in order:
                    program, arguments = builds[build]
                    running[build] = int(subprocess.run([HERE / "probe", "spawn", program, *arguments, "--background"], env=profile(Path(root) / build),
                                                        capture_output=True, text=True, check=True).stdout)
                time.sleep(10)
                idle = {b: memory(p) for b, p in running.items()}
                for kind in ("first", "soon", "soon", "after_pause"):
                    if kind == "after_pause":
                        # The first session only fills the system's file cache.
                        if not session:
                            break
                        time.sleep(PAUSE)
                        for build, pid in running.items():
                            found[build]["never_opened"].append(idle[build])
                            found[build]["closed"].append(memory(pid))
                    for build in order:
                        result = json.loads(probe("reopen", 15, running[build]))
                        del result["pid"]
                        if session:
                            found[build][kind].append(result)
                        time.sleep(1)
                        probe("close", running[build])
                        time.sleep(1)
            finally:
                for pid in running.values():
                    stop(pid)
        return found

    session = 0
    while session <= sessions:
        try:
            found = measure(session)
        except RuntimeError as problem:
            # macOS sometimes refuses to picture a window. Such a session is repeated as a whole.
            discarded.append(str(problem)[:300])
            print("discarded:", discarded[-1], file=sys.stderr, flush=True)
            if len(discarded) > 4:
                raise
            time.sleep(10)
            continue
        for build in builds:
            for kind, values in found[build].items():
                results[build][kind] += values
        print("session", session, "of", sessions, "done", file=sys.stderr, flush=True)
        session += 1
    for build in builds:
        results[build]["discarded_sessions"] = len(discarded)
    return results


def idle(seconds):
    """The apps rest side by side: first all in the tray only, then all with their window open."""
    results = {}
    for mode, arguments in (("tray", ["--background"]), ("window", [])):
        with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as root:
            running = {b: int(subprocess.run([HERE / "probe", "spawn", executable(b), *arguments], env=profile(Path(root) / b),
                                             capture_output=True, text=True, check=True).stdout) for b in BUILDS}
            time.sleep(12)
            members = {b: family(p) for b, p in running.items()}
            before = {p: processor_seconds(p) for m in members.values() for p, _ in m}
            time.sleep(seconds)
            for build, group in members.items():
                memory = [{"process": n, "bytes": footprint(p), "cpu_s": round(processor_seconds(p) - before[p], 2)} for p, n in group]
                results[f"{build}/{mode}"] = {"seconds": seconds, "processes": memory,
                                              "unreadable": sum(m["bytes"] is None for m in memory),
                                              "bytes": sum(m["bytes"] or 0 for m in memory)}
            for pid in running.values():
                stop(pid)
    return results


def samples(folder: Path):
    """Files made here, so nobody's photos are needed: layered noise compresses much like a photo."""
    folder.mkdir()
    noise = "nullsrc=s=4608x3456,geq=lum='128+50*sin(X/310)*cos(Y/270)+30*sin((X+Y)/47)+random(1)*22':cb='128+30*sin(X/520)':cr='128+30*cos(Y/430)'"
    subprocess.run(["ffmpeg", "-loglevel", "error", "-f", "lavfi", "-i", noise, "-frames:v", "1", "-q:v", "3", folder / "photo.jpg"], check=True)
    graphic = "testsrc2=s=2880x1800"
    subprocess.run(["ffmpeg", "-loglevel", "error", "-f", "lavfi", "-i", graphic, "-frames:v", "1", folder / "graphic.png"], check=True)
    return sorted(folder.iterdir())


def convert(runs):
    results = {}
    with tempfile.TemporaryDirectory() as root:
        files = samples(Path(root) / "samples")
        for number in range(runs + 1):
            for file in files:
                for build in ("python", "gpui") if number % 2 else ("gpui", "python"):
                    place = Path(root) / f"{number}-{file.stem}-{build}"
                    env = profile(place)
                    shutil.copy(file, place / "watch")
                    done = subprocess.run(["/usr/bin/time", "-l", executable(build), "scan"], env=env, capture_output=True, text=True)
                    made = [f for f in (place / "watch/airdrop-compress").rglob("*") if f.is_file()]
                    if done.returncode or not made:
                        sys.exit(f"{build} didn't convert {file.name}: {done.stdout[-500:]} {done.stderr[-500:]}")
                    if number:
                        results.setdefault(f"{build}/{file.name}", []).append({
                            "seconds": float(re.search(r"([\d.]+) real", done.stderr)[1]),
                            "peak_bytes": int(re.search(r"(\d+)  maximum resident", done.stderr)[1]),
                            "before": file.stat().st_size, "after": sum(f.stat().st_size for f in made)})
    return results


def shots():
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as root:
        running = {b: int(subprocess.run([HERE / "probe", "spawn", executable(b)], env=profile(Path(root) / b), capture_output=True, text=True, check=True).stdout) for b in BUILDS}
        time.sleep(4)
        for build, pid in running.items():
            subprocess.run([HERE / "probe", "shot", str(pid), HERE / f"results/window-{build}.png"], check=True)
            stop(pid)


def sizes():
    results = {}
    with tempfile.TemporaryDirectory() as root:
        for build, (app, name) in BUILDS.items():
            # Dropfold ships for two processor types, the others for one. Compare one with one.
            copy = Path(root) / build / app.name
            shutil.copytree(app, copy, symlinks=True)
            binary = copy / "Contents/MacOS" / name
            if "x86_64" in output("lipo", "-archs", binary):
                subprocess.run(["lipo", binary, "-thin", "arm64", "-output", binary], check=True)
                subprocess.run(["codesign", "--force", "--sign", "-", copy], check=True, capture_output=True)
            image = Path(root) / f"{build}.dmg"
            subprocess.run(["hdiutil", "create", "-quiet", "-volname", build, "-srcfolder", copy, "-format", "ULMO", image], check=True)
            files = [f for f in copy.rglob("*") if f.is_file() and not f.is_symlink()]
            results[build] = {"installed_bytes": sum(f.stat().st_size for f in files), "files": len(files),
                              "download_bytes_same_compression": image.stat().st_size}
    return results


if __name__ == "__main__":
    kind = sys.argv[1]
    if kind == "shots":
        sys.exit(shots())
    number = int(sys.argv[2]) if len(sys.argv) > 2 else {"start": 7, "reopen": 5, "idle": 10, "convert": 4}.get(kind)
    before = quiet() if kind != "sizes" else busy()
    results = {"start": start, "reopen": reopen, "idle": idle, "convert": convert}[kind](number) if number else sizes()
    record = {"when": time.strftime("%Y-%m-%d %H:%M"), "busy_percent_before": round(before), "busy_percent_after": round(busy()),
              "macos": output("sw_vers", "-productVersion").strip(), "chip": output("sysctl", "-n", "machdep.cpu.brand_string").strip(),
              "power": output("pmset", "-g", "batt").splitlines()[0], "results": results}
    (HERE / "results").mkdir(exist_ok=True)
    (HERE / f"results/{kind}.json").write_text(json.dumps(record, indent=1))
    if kind == "start":
        for build, runs in results.items():
            for key in ("window_ms", "content_ms"):
                values = [r[key] for r in runs if r[key] is not None]
                print(build, key, f"n={len(values)}", f"median={statistics.median(values):.0f} min={min(values):.0f} max={max(values):.0f}" if values else "none")
    elif kind == "reopen":
        for build, result in results.items():
            for when in ("first", "soon", "after_pause"):
                for key in ("window_ms", "content_ms"):
                    values = [r[key] for r in result[when] if r[key] is not None]
                    print(build, when, key, f"n={len(values)}", f"median={statistics.median(values):.0f} min={min(values):.0f} max={max(values):.0f}" if values else "none")
            for when in ("never_opened", "closed"):
                values = [m["bytes"] / 1e6 for m in result[when]]
                print(build, when, f"median={statistics.median(values):.1f} min={min(values):.1f} max={max(values):.1f} MB", "unreadable:", sum(m["unreadable"] for m in result[when]), result[when][-1]["processes"])
    elif kind == "convert":
        for key, runs in results.items():
            seconds = [r["seconds"] for r in runs]
            print(key, f"median={statistics.median(seconds):.2f}s min={min(seconds):.2f} max={max(seconds):.2f}", f"peak={statistics.median(r['peak_bytes'] for r in runs) / 1e6:.0f}MB", runs[0]["before"], "to", runs[0]["after"])
    elif kind == "idle":
        for key, r in results.items():
            print(key, f"{r['bytes'] / 1e6:.1f} MB", "unreadable:", r["unreadable"], [(p["process"], round((p["bytes"] or 0) / 1e6, 1), p["cpu_s"]) for p in r["processes"]])
    else:
        print(json.dumps(results, indent=1))
    print("computer busy:", record["busy_percent_before"], "% before,", record["busy_percent_after"], "% after")
