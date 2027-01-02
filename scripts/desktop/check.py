#!/usr/bin/env python3
"""Ferret in a real desktop, with a real mouse, keyboard, screen reader and other programs.

    scripts/desktop/session.sh scripts/desktop/check.py <ferret-rs> first
    scripts/desktop/session.sh scripts/desktop/check.py <ferret-rs> reader
    scripts/desktop/session.sh scripts/desktop/check.py <ferret-rs> system
    scripts/desktop/session.sh scripts/desktop/check.py <ferret-rs> chooser
    scripts/desktop/session.sh scripts/desktop/check.py <ferret-rs> share <wayland|x11> <wayland|x11>

`first` is the first quarter of an hour of somebody new, `reader` what Orca says, `system`
what the desktop and Ferret ask of each other, `chooser` the
Open and Save window of other programs, and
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
    program = desk.Program("ferret", [sys.argv[1], str(FILES)], x11, RUST_LOG="warn,ferret_app::dnd=debug")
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
    # Orca stops, inside of its own library, when the list changes while it still reads the
    # window that has just come: it is typed once it has said it.
    says("Go Anywhere", lambda: key("Control", "k"))
    while size != (size := log.stat().st_size):
        time.sleep(1)
    says("New Folder", lambda: write("new fo"))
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
        # GTK now and then tells the window below only when the button is already up, and gives
        # up: nothing was taken, and the hand tries once more. Anything else is a failure.
        for again in (True, False):
            drag(source, middle(window, "folder"), begun=lambda: peer.hears("begin"))
            end = peer.hears("end")
            if end["action"] or not again:
                break
            print("XDND let go before the window was told: once more", flush=True)
        try:
            until("the file in the folder", lambda: (FILES / "folder/dragged.txt").is_file())
        except AssertionError as e:
            raise AssertionError(f"{e}; the other program was told: {end}") from e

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


def system():
    """What the desktop and other programs ask of Ferret, and what it asks of them."""
    program, window = ferret()
    entry = HOME / ".local/share/applications/ferret-rs.desktop"
    entry.parent.mkdir(parents=True)
    source = (HERE.parent.parent / "packaging/linux/ferret-rs.desktop").read_text()
    entry.write_text(source.replace("Exec=ferret-rs", f"Exec={sys.argv[1]}"))
    subprocess.run(["update-desktop-database", str(entry.parent)], check=False)
    subprocess.run(["dbus-update-activation-environment", "WAYLAND_DISPLAY=ferret-desk"], check=True)

    def new(what, *command):
        """The window that comes when something is asked."""
        before = {w["pid"] for w in desk.windows()}
        env = {**os.environ, "WAYLAND_DISPLAY": "ferret-desk"}
        subprocess.run(command, check=True, env=env, stdout=subprocess.DEVNULL)
        got = until(what, lambda: [w for w in desk.windows() if w["pid"] not in before], 20)
        until(f"the files of {what}", lambda: named(got[0]["pid"], "beta.txt"))
        desk.shot(what.replace(" ", "-"))
        return got[0]["pid"]

    # Folders with Ferret, and what "Show in folder" does.
    subprocess.run([sys.argv[1], "--take-folders"], check=True)
    uri = (FILES / "beta.txt").as_uri()
    ask = ["gdbus", "call", "--session", "-d", "org.freedesktop.FileManager1", "-o", "/org/freedesktop/FileManager1",
           "-m", "org.freedesktop.FileManager1.ShowItems", f"['{uri}']", ""]
    os.kill(new("shown in its folder", *ask), signal.SIGTERM)
    os.kill(new("a folder opened by the desktop", "gio", "open", FILES.as_uri()), signal.SIGTERM)
    subprocess.run([sys.argv[1], "--give-back-folders"], check=False)
    service = HOME / ".local/share/dbus-1/services/org.freedesktop.FileManager1.service"
    assert not service.exists(), "the file of the bus stays"

    # The right button asks at the end.
    window = place(program.pid, 0, 40, 900, 900)
    drag(middle(window, "alpha.txt"), middle(window, "folder"), 3)
    until("the question", lambda: named(program.pid, "Link Here"))
    desk.shot("right-button")
    click(*middle(window, "Link Here"))
    until("the link", lambda: (FILES / "folder/alpha.txt").is_symlink())

    # Two fingers: back, and forward.
    click(*middle(window, "folder"))
    key("Return")
    until("the folder open", lambda: not named(program.pid, "gamma.txt"))
    desk.move(600, 600)
    desk.swipe(1)
    until("back with two fingers", lambda: named(program.pid, "gamma.txt"))
    desk.swipe(-1)
    until("forward with two fingers", lambda: not named(program.pid, "gamma.txt"))
    program.close()


def chooser():
    """Another program opens and saves with Ferret, through the portal of the desktop."""
    from gi.repository import Gio, GLib

    _, first_window = ferret()
    subprocess.run(["dbus-update-activation-environment", "WAYLAND_DISPLAY=ferret-desk", "XDG_CURRENT_DESKTOP=GNOME"],
                   check=True)
    subprocess.run([sys.argv[1], "--take-file-window"], check=True)
    mine = HOME / ".config/xdg-desktop-portal/gnome-portals.conf"
    assert "FileChooser=ferret;" in mine.read_text(), mine.read_text()
    bus = Gio.bus_get_sync(Gio.BusType.SESSION)
    answers = []

    def said(_bus, _from, _path, _of, _name, values):
        answers.append(values.unpack())

    bus.signal_subscribe("org.freedesktop.portal.Desktop", "org.freedesktop.portal.Request", "Response", None, None,
                         Gio.DBusSignalFlags.NO_MATCH_RULE, said)
    bus.call_sync("org.freedesktop.DBus", "/org/freedesktop/DBus", "org.freedesktop.DBus", "AddMatch",
                  GLib.Variant("(s)", ("type='signal',interface='org.freedesktop.portal.Request'",)), None, 0, -1)

    def ask(method, title, **options):
        """The window that comes, and what is answered to who asked."""
        answers.clear()
        before = {w["pid"] for w in desk.windows()}
        # The user is in another program when it asks.
        click(first_window["x"] + 450, first_window["y"] + 700)
        bus.call_sync("org.freedesktop.portal.Desktop", "/org/freedesktop/portal/desktop",
                      "org.freedesktop.portal.FileChooser", method,
                      GLib.Variant("(ssa{sv})", ("", title, options)), None, 0, 30000)
        got = until(title, lambda: [w for w in desk.windows() if w["pid"] not in before], 20)[0]
        until(f"the files of {title}", lambda: named(got["pid"], "folder"))
        time.sleep(0.5)
        # It has to come in front, with the keyboard, without anybody looking for it.
        front = desk.js("global.display.focus_window ? global.display.focus_window.get_pid() : 0")
        assert front == got["pid"], f"{title} is behind"
        return place(got["pid"], 300, 100, 1040, 700)

    def answer():
        def come():
            GLib.MainContext.default().iteration(False)
            return answers
        return until("the answer", come)[0]

    folder = GLib.Variant("ay", bytes(FILES) + b"\0")
    texts = GLib.Variant("a(sa(us))", [("Letters", [(0, "a*.txt")]), ("Everything", [(0, "*")])])
    window = ask("OpenFile", "Open a letter", current_folder=folder, filters=texts,
                 accept_label=GLib.Variant("s", "_Take it"))
    assert not named(window["pid"], "beta.txt"), "the filter does nothing"
    click(*middle(window, "alpha.txt"))
    desk.shot("chooser-open")
    click(*middle(window, "Take it"))
    code, results = answer()
    assert (code, results["uris"]) == (0, [(FILES / "alpha.txt").as_uri()]), (code, results)

    window = ask("SaveFile", "Keep it", current_folder=folder, current_name=GLib.Variant("s", "new.txt"))
    write("mine")
    desk.shot("chooser-save")
    key("Return")
    code, results = answer()
    assert (code, results["uris"]) == (0, [(FILES / "mine.txt").as_uri()]), (code, results)

    ask("OpenFile", "Nothing", current_folder=folder)
    key("Escape")
    assert answer()[0] == 1

    subprocess.run([sys.argv[1], "--give-back-file-window"], check=True)
    assert not mine.exists()


desk.start()
{"chooser": chooser, "first": first, "reader": reader, "share": share, "system": system}[sys.argv[2]](*sys.argv[3:])
print("done")
