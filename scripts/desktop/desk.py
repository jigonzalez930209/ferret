"""The hands and the eyes of the tests in the desktop of session.sh."""
import json
import os
import pathlib
import queue
import subprocess
import threading
import time

import gi

gi.require_version("Atspi", "2.0")
from gi.repository import Atspi, Gio, GLib  # noqa: E402

LOGS = pathlib.Path(os.environ["DESK_LOGS"])
KEYS = {"Down": 0xFF54, "Up": 0xFF52, "Left": 0xFF51, "Right": 0xFF53, "Return": 0xFF0D, "Escape": 0xFF1B,
        "Tab": 0xFF09, "Control": 0xFFE3, "Shift": 0xFFE1, "space": 0x20, "Home": 0xFF50, "Insert": 0xFF63, "Delete": 0xFFFF, "F2": 0xFFBF}
bus = Gio.bus_get_sync(Gio.BusType.SESSION)


def js(code):
    """Something done by the desktop itself."""
    answer = bus.call_sync("org.gnome.Shell", "/org/gnome/Shell", "org.gnome.Shell", "Eval",
                           GLib.Variant("(s)", (code,)), None, 0, 10000, None).unpack()
    if not answer[0]:
        raise RuntimeError(f"{code}: {answer[1]}")
    return json.loads(answer[1]) if answer[1] else None


def until(what, so, seconds=15):
    end = time.monotonic() + seconds
    while time.monotonic() < end:
        if (got := so()):
            return got
        time.sleep(0.05)
    shot("failed")
    raise AssertionError(f"never: {what}")


def start():
    js("""const {Clutter} = imports.gi; const seat = global.stage.context.get_backend().get_default_seat();
          global.hand = seat.create_virtual_device(Clutter.InputDeviceType.POINTER_DEVICE);
          global.keys = seat.create_virtual_device(Clutter.InputDeviceType.KEYBOARD_DEVICE);
          1""")
    # While it starts, something without color is over all and takes the clicks.
    end = time.monotonic() + 15
    while js("Main.layoutManager._startingUp") and time.monotonic() < end:
        time.sleep(0.1)
    js("Main.layoutManager._coverPane?.hide(); 1")
    # And it ends with all the windows shown small, at once or a while later.
    js("Main.overview.connect('shown', () => Main.overview.hide()); 1")
    still = 0
    end = time.monotonic() + 30
    while still < 15:
        assert time.monotonic() < end, "the desktop does not get ready"
        away = js("if (Main.overview.visible) Main.overview.hide(); !Main.overview.visible")
        still = still + 1 if away else 0
        time.sleep(0.1)


def move(x, y):
    # The first one of all goes only up or down.
    for near in (x + 1, x):
        js(f"global.hand.notify_absolute_motion(imports.gi.GLib.get_monotonic_time(), {near}, {y}); 1")
    time.sleep(0.02)


def button(down, which=1):
    js(f"global.hand.notify_button(imports.gi.GLib.get_monotonic_time(), {which}, {int(down)}); 1")
    time.sleep(0.05)


def click(x, y):
    move(x, y)
    # Without a graphics card, a picture takes this long.
    time.sleep(0.15)
    button(True)
    time.sleep(0.1)
    button(False)


def drag(begin, end, which=1, begun=None):
    move(*begin)
    button(True, which)
    for i in range(1, 21):
        move(*(a + (b - a) * i / 20 for a, b in zip(begin, end)))
        # Another program may take a while to begin: let go before that, nothing is dragged.
        if i == 2 and begun:
            begun()
    # As a hand does: it stops before it lets go.
    for i in range(6):
        move(end[0] + i % 2, end[1])
        time.sleep(0.05)
    button(False, which)


def swipe(way):
    """Two fingers on a touchpad, to the right (1) or to the left (-1)."""
    for i in range(12):
        end = "HORIZONTAL" if i == 11 else "NONE"
        # The desktop counts to where the view goes, which is the other way.
        js(f"""const {{Clutter}} = imports.gi;
               global.hand.notify_scroll_continuous(imports.gi.GLib.get_monotonic_time(), {-25 * way}, 0,
                   Clutter.ScrollSource.FINGER, Clutter.ScrollFinishFlags.{end}); 1""")
        time.sleep(0.02)
    time.sleep(0.5)


def key(*names):
    codes = [KEYS.get(n) or ord(n) for n in names]
    for code, down in [(c, 1) for c in codes] + [(c, 0) for c in reversed(codes)]:
        js(f"global.keys.notify_keyval(imports.gi.GLib.get_monotonic_time(), {code}, {down}); 1")
        time.sleep(0.02)
    time.sleep(0.1)


def write(text):
    for letter in text:
        key(letter)


def windows():
    return js("""global.get_window_actors().map(a => a.meta_window).filter(w => w.get_window_type() == 0).map(w => {
        const r = w.get_frame_rect(), b = w.get_buffer_rect();
        return {title: w.get_title(), pid: w.get_pid(), x: r.x, y: r.y, w: r.width, h: r.height, bx: b.x, by: b.y,
                x11: w.get_client_type() == 1, focus: w.has_focus()}; })""")


def place(pid, x, y, w, h):
    """Puts the window of a program there, on top and with the keyboard."""
    def there():
        js(f"""for (const a of global.get_window_actors()) {{ const w = a.meta_window;
                if (w.get_pid() == {pid} && w.get_window_type() == 0) {{ w.move_resize_frame(true, {x}, {y}, {w}, {h});
                w.activate(global.get_current_time()); }} }} 1""")
        time.sleep(0.2)
        return [i for i in windows() if i["pid"] == pid and i["focus"] and abs(i["x"] - x) + abs(i["y"] - y) < 3]

    return until("its window in its place", there, 20)[0]


def shot(name):
    file = LOGS / f"{name}.png"
    bus.call_sync("org.gnome.Shell.Screenshot", "/org/gnome/Shell/Screenshot", "org.gnome.Shell.Screenshot", "Screenshot",
                  GLib.Variant("(bbs)", (True, False, str(file))), None, 0, 10000, None)
    return file


def nodes(pid):
    """All that a screen reader can find in a program."""
    desktop = Atspi.get_desktop(0)
    for i in range(desktop.get_child_count()):
        app = desktop.get_child_at_index(i)
        if app and app.get_process_id() == pid:
            left = [app]
            while left:
                node = left.pop()
                # What it was a moment ago is not where it is now.
                node.clear_cache_single()
                yield node
                try:
                    left += [c for c in (node.get_child_at_index(n) for n in range(node.get_child_count())) if c]
                except GLib.Error:
                    # It has gone while it was being read.
                    continue


def named(pid, text):
    for node in nodes(pid):
        try:
            if node.get_name() == text:
                box = node.get_extents(Atspi.CoordType.WINDOW)
                if box.width > 0 and box.height > 0:
                    return box
        except GLib.Error:
            continue
    return None


def middle(window, text):
    """Where on the screen something with this name is, once it is still."""
    last = []

    def still():
        box = named(window["pid"], text)
        last.append(box and (box.x, box.y, box.width, box.height))
        return box if len(last) > 1 and last[-1] and last[-1] == last[-2] else None

    box = until(f"{text} in {window['title']}", still)
    return window["bx"] + box.x + min(box.width / 2, 40), window["by"] + box.y + box.height / 2


class Program:
    def __init__(self, name, command, x11=False, **env):
        env = {**os.environ, **env}
        if x11:
            env.pop("WAYLAND_DISPLAY", None)
            env.update(DISPLAY=shell_env("DISPLAY"), XAUTHORITY=shell_env("XAUTHORITY"), GDK_BACKEND="x11")
        else:
            env.pop("DISPLAY", None)
            env.update(WAYLAND_DISPLAY="ferret-desk", GDK_BACKEND="wayland")
        self.log = open(LOGS / f"{name}.log", "w")
        self.process = subprocess.Popen(command, env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                        stderr=self.log, text=True)
        self.pid, self.said = self.process.pid, queue.Queue()
        threading.Thread(target=self.read, daemon=True).start()

    def read(self):
        for line in self.process.stdout:
            if line.startswith("{"):
                self.said.put(json.loads(line))

    def ask(self, **what):
        self.process.stdin.write(json.dumps(what) + "\n")
        self.process.stdin.flush()

    def hears(self, event, seconds=8):
        end = time.monotonic() + seconds
        while (left := end - time.monotonic()) > 0:
            try:
                got = self.said.get(timeout=left)
            except queue.Empty:
                break
            if got["event"] == event:
                return got
        shot("failed")
        raise AssertionError(f"the other program did not say {event}")

    def close(self):
        self.process.terminate()
        self.process.wait(10)
        self.log.close()


def shell_env(name):
    """The X11 of this desktop, which it tells to those that it starts."""
    return js(f"imports.gi.GLib.getenv('{name}')") or ""
