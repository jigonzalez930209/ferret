#!/usr/bin/env python3
"""How long each file manager takes to open a folder: from starting it until it stops working.

    cargo build --release -p ferret-app
    scripts/desktop/session.sh scripts/desktop/window-times.py target/release/ferret-rs [folder on the disk]

It is measured the same for all, from outside: the time its processes keep the processor busy,
and the most memory they take. In the desktop of session.sh, that nobody sees.
"""
import os
import pathlib
import shutil
import signal
import statistics
import subprocess
import sys
import tempfile
import time

TICK = os.sysconf("SC_CLK_TCK")
# Idle: this long with less than 5 % of one processor.
QUIET, LIMIT = 2.0, 180.0
RUNTIME = os.environ["XDG_RUNTIME_DIR"].encode()


def its(name):
    """The processes of that name that belong to this desktop, never those of whoever runs it."""
    for entry in pathlib.Path("/proc").iterdir():
        if not entry.name.isdigit():
            continue
        try:
            if os.path.basename(os.readlink(entry / "exe")) != name:
                continue
            if b"XDG_RUNTIME_DIR=" + RUNTIME not in (entry / "environ").read_bytes().split(b"\0"):
                continue
            stat = (entry / "stat").read_text().rsplit(")", 1)[1].split()
            status = (entry / "status").read_text()
        except OSError:
            continue
        memory = next((int(line.split()[1]) for line in status.splitlines() if line.startswith("VmRSS")), 0)
        yield int(entry.name), (int(stat[11]) + int(stat[12])) / TICK, memory


def stop(name):
    end = time.monotonic() + 10
    while running := list(its(name)):
        for pid, *_ in running:
            try:
                os.kill(pid, signal.SIGKILL if time.monotonic() > end else signal.SIGTERM)
            except ProcessLookupError:
                pass
        time.sleep(0.1)


def once(name, command, env):
    stop(name)
    begin = time.monotonic()
    started = subprocess.Popen(command, env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    seen, most, busy_until, samples = 0.0, 0, begin, [(begin, 0.0)]
    try:
        while (now := time.monotonic()) - begin < LIMIT:
            found = list(its(name))
            used = max(seen, sum(cpu for _, cpu, _ in found))
            most = max(most, sum(memory for *_, memory in found))
            samples.append((now, used))
            # Busy while the last half second took more than 5 % of it.
            before = next((u for t, u in reversed(samples) if now - t >= 0.5), 0.0)
            if used - before > 0.025:
                busy_until = now
            seen = used
            if seen and now - busy_until >= QUIET:
                return busy_until - begin, most / 1024
            time.sleep(0.05)
        raise RuntimeError(f"{name} did not get quiet in {LIMIT:.0f} s")
    finally:
        stop(name)
        started.wait(10)


def main():
    ferret = pathlib.Path(sys.argv[1]).resolve()
    disk = sys.argv[2] if len(sys.argv) > 2 else "target/tmp"
    os.makedirs(disk, exist_ok=True)
    work = pathlib.Path(tempfile.mkdtemp(prefix="window-times.", dir=disk)).resolve()
    try:
        # With its settings next to it, and not those of whoever runs this.
        (work / "ferret-portable-data").mkdir()
        (work / "ferret-portable-data/settings.toml").write_text("welcomed = true\n")
        program = work / "ferret-rs"
        shutil.copy(ferret, program)
        env = dict(os.environ, WAYLAND_DISPLAY="ferret-desk", GDK_BACKEND="wayland", QT_QPA_PLATFORM="wayland")
        env.pop("DISPLAY", None)
        managers = [("Ferret", "ferret-rs", [str(program)]),
                    ("GNOME Files", "nautilus", ["nautilus", "--new-window"]),
                    ("Dolphin", "dolphin", ["dolphin", "--new-window"])]
        print("| Files | Program | Until quiet | Most memory |\n|---|---|---|---|")
        for count in (1_000, 100_000):
            folder = work / str(count)
            folder.mkdir()
            for i in range(count):
                (folder / f"file {i}.txt").touch()
            os.sync()
            for title, name, command in managers:
                if name != "ferret-rs" and not shutil.which(name):
                    print(f"| {count:,} | {title} | not installed | |")
                    continue
                try:
                    runs = [once(name, command + [str(folder)], env) for _ in range(3)]
                except RuntimeError as error:
                    print(f"| {count:,} | {title} | {error} | |")
                    continue
                took, memory = (statistics.median(values) for values in zip(*runs))
                print(f"| {count:,} | {title} | {took:.2f} s | {memory:.0f} MB |", flush=True)
    finally:
        shutil.rmtree(work, ignore_errors=True)


main()
