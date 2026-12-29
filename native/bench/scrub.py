#!/usr/bin/env python3
"""Times opening a folder and holding Next, in the real app on a hidden display.

  native/bench/scrub.py <pixvitta built with -DPIXVITTA_BENCH=ON> <folder> [seconds]

Prints only counts and timings: the app logs indexes, never names, and takes
no screenshots. The app gets its own settings and cache, and no way to the
user's screen, sound or running apps.
"""
import os
import pathlib
import subprocess
import sys
import tempfile
import time

HOLDS = 7
SCREEN = pathlib.Path(__file__).resolve().parents[2] / ".agents/skills/this-machine/screen.sh"


def events(log):
    lines = log.read_text().splitlines() if log.exists() else []
    return sorted((int(at), event, role, int(index)) for at, event, role, index in map(str.split, lines))


def wait_for(app, log, done, seconds=120):
    """Reads the log until `done` says so. This is the driver, not a test: it polls."""
    deadline = time.monotonic() + seconds
    while True:
        seen = events(log)
        if done(seen):
            return True
        if app.poll() is not None:
            sys.exit(f"The app quit (code {app.returncode})")
        if time.monotonic() > deadline:
            return False
        time.sleep(0.05)


def picks(seen, event, role):
    return [(at, index) for at, what, whose, index in seen if (what, whose) == (event, role)]


def shown(seen, kind, role):
    """When each index's picture of a kind was first on screen: the frame after it was painted."""
    result, ready, painted = {}, set(), []
    for at, event, whose, index in seen:
        if whose == role and event == kind:
            ready.add(index)
        elif whose == role and event == "paint" and index in ready:
            painted.append(index)
        elif event == "frame":
            for index in painted:
                result.setdefault(index, at)
            painted = []
    return result


def settled(seen, role):
    wanted = {index for at, index in picks(seen, "want", role)}
    return bool(wanted) and wanted <= shown(seen, "thumbnail", role).keys() | {i for at, i in picks(seen, "failed", role)}


def quiet(seen, role):
    """Whether nothing asked for is still to come: each was made, dropped or failed."""
    waiting = {}
    for at, event, whose, index in seen:
        if whose == role and event == "want":
            waiting[index] = waiting.get(index, 0) + 1
        elif whose == role and event in ("done", "wasted", "skip"):
            waiting[index] = waiting.get(index, 0) - 1
    return all(count <= 0 for count in waiting.values())


def percentile(values, share):
    return sorted(values)[min(len(values) - 1, int(len(values) * share))] if values else float("nan")


def main():
    app_path, folder = sys.argv[1:3]
    seconds = float(sys.argv[3]) if len(sys.argv) > 3 else 4
    screen = dict(part.split("=") for part in subprocess.check_output([SCREEN], text=True).split())
    with tempfile.TemporaryDirectory(prefix="pixvitta-bench-") as scratch:
        scratch = pathlib.Path(scratch)
        log = scratch / "log"
        for name in ("config", "cache", "data", "runtime"):
            (scratch / name).mkdir(mode=0o700)
        env = {key: value for key, value in os.environ.items() if not key.startswith(("WAYLAND", "PULSE", "PIPEWIRE"))}
        env |= {
            "DISPLAY": screen["DISPLAY"], "QT_QPA_PLATFORM": "xcb", "DBUS_SESSION_BUS_ADDRESS": "disabled:",
            "XDG_CONFIG_HOME": str(scratch / "config"), "XDG_CACHE_HOME": str(scratch / "cache"),
            "XDG_DATA_HOME": str(scratch / "data"), "XDG_RUNTIME_DIR": str(scratch / "runtime"),
            # Silent: no sound server and no sound card.
            "PULSE_SERVER": str(scratch / "none"), "ALSA_CONFIG_PATH": "/dev/null",
            "PIXVITTA_BENCH_LOG": str(log),
        }
        with open(scratch / "errors", "wb") as errors:
            app = subprocess.Popen([app_path, folder], env=env, stdout=errors, stderr=errors)
        try:
            measure(app, log, env, seconds)
            # The app's own messages name files, so only their number is told.
            print(f"\nMessages the app logged: {len((scratch / 'errors').read_bytes().splitlines())}")
        finally:
            app.terminate()
            app.wait()
            os.kill(int(screen["XVFB_PID"]), 15)


def measure(app, log, env, seconds):
    xdotool = lambda *arguments: subprocess.check_output(["xdotool", *arguments], env=env, text=True)
    window = xdotool("search", "--sync", "--onlyvisible", "--class", "pixvitta").split()[0]
    filled = wait_for(app, log, lambda seen: settled(seen, "tile"))
    seen = events(log)
    opened = next(at for at, event, *_ in seen if event == "open")
    tiles = shown(seen, "thumbnail", "tile")
    since = lambda at: (at - opened) / 1e6
    print("OPENING THE FOLDER, no thumbnails cached")
    print(f"  thumbnails asked for      {len({i for at, i in picks(seen, 'want', 'tile')})}")
    print(f"  first one on screen       {since(min(tiles.values())):.0f} ms" if tiles else "  none shown")
    print(f"  all of them on screen     {since(max(tiles.values())):.0f} ms" if filled and tiles else "  not all shown in 120 s")

    xdotool("windowfocus", "--sync", window)
    began = time.monotonic_ns()
    moves, gaps, stalls, visited, pictured = 0, [], [], 0, 0
    last, filling, missing = [], [], 0
    for hold in range(HOLDS):
        pressed = time.monotonic_ns()
        xdotool("keydown", "Right")
        time.sleep(seconds)
        xdotool("keyup", "Right")
        released = time.monotonic_ns()
        recent = lambda seen: [event for event in seen if event[0] >= pressed]

        def on_screen(seen):
            """When the last file first had any picture on screen, if it has."""
            seen = recent(seen)
            index = picks(seen, "current", "main")[-1][1]
            times = [shown(seen, kind, "main").get(index) for kind in ("full", "thumbnail")]
            return min((at for at in times if at), default=None)

        if not picks(recent(events(log)), "current", "main"):
            sys.exit("The key never reached the app")
        wait_for(app, log, on_screen, 30)
        wait_for(app, log, lambda seen: all(quiet(seen, role) for role in ("main", "ahead", "tile")), 60)
        everything = events(log)
        seen = recent(everything)
        held = picks(seen, "current", "main")
        # Keys repeat only after a delay, so timing starts at the second move.
        moving = [at for at, index in held][1:]
        moves += len(held)
        gaps += [(b - a) / 1e6 for a, b in zip(moving, moving[1:])]
        frames = [at for at, event, *_ in seen if event == "frame" and moving[0] <= at <= moving[-1]]
        stalls += [(b - a) / 1e6 for a, b in zip(frames, frames[1:])]
        full, quick = shown(seen, "full", "main"), shown(seen, "thumbnail", "main")
        passed = {index for at, index in held}
        visited += len(passed)
        pictured += len(passed & (full.keys() | quick.keys()))
        at = on_screen(everything)
        if at:
            last.append(max(0, (at - released) / 1e6))
        else:
            missing += 1
        ends = [at for at, event, role, index in seen if role == "tile" and event in ("done", "wasted", "skip")]
        filling.append(max(0, (max(ends, default=released) - released) / 1e6))
    seen = [event for event in events(log) if event[0] >= began]
    print(f"\nHOLDING NEXT, {HOLDS} times for {seconds:g} s")
    print(f"  files passed              {moves}")
    print(f"  got a picture on screen   {pictured} of {visited}")
    print(f"  between moves             median {percentile(gaps, .5):.0f} ms, p95 {percentile(gaps, .95):.0f} ms, longest {max(gaps, default=0):.0f} ms")
    print(f"  between frames            p95 {percentile(stalls, .95):.0f} ms, longest {max(stalls, default=0):.0f} ms")
    print(f"  after release, last file  median {percentile(last, .5):.0f} ms, longest {max(last, default=0):.0f} ms, never shown {missing}")
    print(f"  after release, filmstrip  median {percentile(filling, .5):.0f} ms, longest {max(filling):.0f} ms still working")
    print("\n  work       done  thrown away  never started  busy s  thrown-away s")
    for role in ("main", "ahead", "tile"):
        count = {event: len(picks(seen, event, role)) for event in ("done", "wasted", "skip")}
        started, busy = {}, {"done": 0, "wasted": 0}
        for at, event, whose, index in seen:
            if whose == role and event == "start":
                started[index] = at
            elif whose == role and event in busy and index in started:
                busy[event] += (at - started.pop(index)) / 1e9
        print(f"  {role:8} {count['done']:6} {count['wasted']:12} {count['skip']:14} {sum(busy.values()):7.1f} {busy['wasted']:14.1f}")


if __name__ == "__main__":
    main()
