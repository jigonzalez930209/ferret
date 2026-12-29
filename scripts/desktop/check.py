#!/usr/bin/env python3
"""Ferret in a real desktop, with a real mouse, keyboard, screen reader and other programs.

    scripts/desktop/session.sh scripts/desktop/check.py <ferret-rs> first
    scripts/desktop/session.sh scripts/desktop/check.py <ferret-rs> reader
    scripts/desktop/session.sh scripts/desktop/check.py <ferret-rs> share <wayland|x11> <wayland|x11>

`first` is the first quarter of an hour of somebody new, `reader` what Orca says, and
`share` files that go to and come from another program, by dragging and with the clipboard,
with the window system of Ferret and that of the other one.
"""
import atexit
import os
import pathlib
import signal
import subprocess
import sys
import time

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
import desk  # noqa: E402
from desk import click, drag, key, middle, named, place, until, write  # noqa: E402

HOME = pathlib.Path(os.environ["HOME"])
FILES = HOME / "files"
HERE = pathlib.Path(__file__).resolve().parent


def ferret(x11=False, welcomed=True):
    (FILES / "folder").mkdir(parents=True)
    for name in ("alpha.txt", "beta.txt", "gamma.txt"):
        (FILES / name).write_text(name)
    config = HOME / ".config/ferret-rs"
    config.mkdir(parents=True)
    if welcomed:
        (config / "settings.toml").write_text("welcomed = true\n")
    program = desk.Program("ferret", [sys.argv[1], str(FILES)], x11)
    window = place(program.pid, 0, 40, 900, 900)
    assert window["x11"] == x11, window
    until("the files", lambda: named(program.pid, "alpha.txt"))
    return program, window


def first():
    """What is tried first, and nothing that has to be read before."""
    program, window = ferret(welcomed=False)
    sees = lambda text: until(f"{text} on the screen", lambda: named(program.pid, text))
    sees("Welcome to Ferret")
    for title in ("What are you used to?", "Size and places", "Good to know"):
        click(*middle(window, "Next"))
        sees(title)
        # The window goes to its new height.
        time.sleep(0.5)
    desk.shot("first-welcome")
    click(*middle(window, "Start"))
    until("the end of the welcome", lambda: not named(program.pid, "Welcome to Ferret"))
    # A folder of one's own.
    click(*middle(window, "alpha.txt"))
    key("Control", "Shift", "n")
    time.sleep(0.5)
    desk.shot("first-folder")
    key("Control", "a")
    write("trip")
    key("Return")
    until("the new folder", lambda: (FILES / "trip").is_dir())
    # A file goes into it.
    click(*middle(window, "beta.txt"))
    key("Control", "c")
    x, y = middle(window, "trip")
    click(x, y)
    key("Return")
    until("the folder open", lambda: not named(program.pid, "gamma.txt"))
    key("Control", "v")
    until("the copy", lambda: (FILES / "trip/beta.txt").is_file())
    assert (FILES / "beta.txt").is_file()
    # Deleted by mistake, and back.
    click(*middle(window, "beta.txt"))
    key("Delete")
    until("the file gone", lambda: not (FILES / "trip/beta.txt").exists())
    key("Control", "z")
    until("the file back", lambda: (FILES / "trip/beta.txt").is_file())
    # Something that is looked for by its name.
    key("Control", "k")
    write("settings")
    time.sleep(0.3)
    desk.shot("first-palette")
    key("Return")
    sees("Themes & Mode")
    desk.shot("first-settings")
    program.close()


def started(command, **how):
    """A program that ends with this one. Python ones say where they were."""
    p = subprocess.Popen(command, **how)
    atexit.register(p.send_signal, signal.SIGABRT)
    return p


def reader():
    """Orca, and what it would say aloud."""
    spoken = desk.LOGS / "spoken.txt"
    spoken.write_text("")
    program, window = ferret()
    socket = f"{os.environ['XDG_RUNTIME_DIR']}/voice"
    voice = started([sys.executable, str(HERE / "voice.py"), socket, str(spoken)])
    until("the voice", lambda: pathlib.Path(socket).exists())
    env = {**os.environ, "WAYLAND_DISPLAY": "ferret-desk", "DISPLAY": desk.shell_env("DISPLAY"),
           "PYTHONFAULTHANDLER": "1", "XAUTHORITY": desk.shell_env("XAUTHORITY"), "SPEECHD_ADDRESS": f"unix_socket:{socket}"}
    orca = started(["orca", "--debug-file", str(desk.LOGS / "orca.txt")], env=env,
                            stdout=subprocess.DEVNULL, stderr=open(desk.LOGS / "orca.err", "w"))
    until("Orca", spoken.read_text, 25)
    # The desktop tells it all of its own first.
    log, size = desk.LOGS / "orca.txt", -1
    while size != (size := log.stat().st_size):
        time.sleep(1)

    def says(what, *do):
        before = len(spoken.read_text())
        for step in do:
            step()
        said = lambda: spoken.read_text()[before:].strip().replace("\n", " | ")
        try:
            until(f"Orca saying {what}", lambda: what.lower() in said().lower())
        finally:
            print(f"{what}: {said()}", flush=True)

    says("folder", lambda: click(*middle(window, "folder")))
    says("alpha.txt", lambda: key("Down"))
    says("beta.txt", lambda: key("Down"))
    says("New Folder", lambda: key("Control", "k"), lambda: write("new fo"))
    key("Escape")
    says("Settings", lambda: key("Control", ","))
    says("Follow the system light", *[lambda: key("Tab")] * 4)
    key("Escape")
    says("entry", lambda: key("F2"))
    key("Escape")
    program.close()


def share(mine, other):
    """Both ways, by dragging and with the clipboard."""
    program, window = ferret(x11=mine == "x11")
    outside = HOME / "outside"
    outside.mkdir()
    for name in ("dragged.txt", "copied.txt", "cut.txt"):
        (outside / name).write_text(name)
    peer = desk.Program("peer", [sys.executable, str(HERE / "peer.py")], other == "x11")
    peer.hears("shown")
    away = place(peer.pid, 920, 40, 660, 900)
    assert away["x11"] == (other == "x11"), away
    source, target = (1250, 260), (1250, 700)
    uri = lambda path: pathlib.Path(path).as_uri()
    results = {}

    def tried(what, do):
        try:
            do()
            results[what] = "yes"
        except AssertionError as e:
            results[what] = f"NO: {e}"
        desk.shot(what.replace(" ", "-"))

    def out():
        drag(middle(window, "alpha.txt"), target)
        assert peer.hears("dropped")["uris"] == [uri(FILES / "alpha.txt")]
        assert (FILES / "alpha.txt").is_file()

    def again():
        # The button was let go over the other program: the window has to know it.
        out()
        out()

    def into():
        peer.ask(give=uri(outside / "dragged.txt"))
        peer.hears("ready")
        drag(source, middle(window, "folder"))
        until("the file in the folder", lambda: (FILES / "folder/dragged.txt").is_file())

    def copy():
        click(*middle(window, "beta.txt"))
        key("Control", "c")
        time.sleep(0.3)
        click(1000, 450)
        for kind, wanted in [("text/uri-list", uri(FILES / "beta.txt")),
                             ("x-special/gnome-copied-files", "copy\n" + uri(FILES / "beta.txt"))]:
            peer.ask(paste=kind)
            got = peer.hears("pasted")["text"]
            assert got and got.strip() == wanted, f"{kind}: {got!r}"

    def paste(way, name):
        # The window that copies has to be the one in use.
        click(1000, 450)
        peer.ask(copy=f"{way}\n{uri(outside / name)}")
        peer.hears("ready")
        time.sleep(0.3)
        click(*middle(window, "gamma.txt"))
        key("Control", "v")
        until(f"{name} here", lambda: (FILES / name).is_file())
        time.sleep(0.3)
        assert (outside / name).is_file() == (way == "copy"), "what was cut is still there"

    tried("dragged out", out)
    tried("dragged out again", again)
    tried("dragged in", into)
    tried("copied out", copy)
    tried("copied in", lambda: paste("copy", "copied.txt"))
    tried("cut in", lambda: paste("cut", "cut.txt"))
    for what, result in results.items():
        print(f"{mine} -> {other}: {what}: {result}")
    peer.close()
    program.close()
    assert set(results.values()) == {"yes"}


desk.start()
{"first": first, "reader": reader, "share": share}[sys.argv[2]](*sys.argv[3:])
print("done")
