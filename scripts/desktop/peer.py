"""Another program, for the tests: it gives a file and takes what is dropped on it.

It is told what to do in lines, and says what happens in lines of JSON.
"""
import json
import sys

import gi

gi.require_version("Gtk", "3.0")
gi.require_version("Gdk", "3.0")
from gi.repository import Gdk, GLib, Gtk  # noqa: E402

COPIED = "x-special/gnome-copied-files"


def say(**what):
    print(json.dumps(what), flush=True)


window = Gtk.Window(title="Peer")
window.set_default_size(700, 600)
box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL)
source, target = Gtk.EventBox(), Gtk.EventBox()
source.add(Gtk.Label(label="Drag me"))
target.add(Gtk.Label(label="Drop here"))
box.pack_start(source, True, True, 0)
box.pack_start(target, True, True, 0)
window.add(box)
given = {"uri": ""}
uris = [Gtk.TargetEntry.new("text/uri-list", 0, 0)]
source.drag_source_set(Gdk.ModifierType.BUTTON1_MASK, uris, Gdk.DragAction.COPY | Gdk.DragAction.MOVE)
source.connect("drag-data-get", lambda _w, _c, data, _i, _t: data.set_uris([given["uri"]]))
source.connect("drag-begin", lambda *_: say(event="begin"))
source.connect("drag-end", lambda _w, c: say(event="end", action=int(c.get_selected_action())))
target.drag_dest_set(Gtk.DestDefaults.ALL, uris, Gdk.DragAction.COPY | Gdk.DragAction.MOVE)
target.connect("drag-data-received", lambda _w, _c, _x, _y, data, _i, _t: say(event="dropped", uris=data.get_uris()))
clipboard = Gtk.Clipboard.get(Gdk.SELECTION_CLIPBOARD)


offered = {"text": ""}


def give(_window, data, _info, _time):
    if data.get_target().name() == COPIED:
        data.set(data.get_target(), 8, offered["text"].encode())
    else:
        data.set_uris(offered["text"].split("\n")[1:])


window.connect("selection-get", give)


def order(_stream, _condition):
    line = sys.stdin.readline()
    if not line:
        Gtk.main_quit()
        return False
    asked = json.loads(line)
    if "give" in asked:
        given["uri"] = asked["give"]
        say(event="ready")
    if "copy" in asked:
        offered["text"] = asked["copy"]
        Gtk.selection_clear_targets(window, Gdk.SELECTION_CLIPBOARD)
        Gtk.selection_owner_set(None, Gdk.SELECTION_CLIPBOARD, Gtk.get_current_event_time())
        Gtk.selection_owner_set(window, Gdk.SELECTION_CLIPBOARD, Gtk.get_current_event_time())
        # After it: in Wayland this is what tells the desktop.
        for kind in (COPIED, "text/uri-list"):
            Gtk.selection_add_target(window, Gdk.SELECTION_CLIPBOARD, Gdk.Atom.intern(kind, False), 0)
        say(event="ready")
    if "paste" in asked:
        data = clipboard.wait_for_contents(Gdk.Atom.intern(asked["paste"], False))
        say(event="pasted", text=bytes(data.get_data()).decode() if data else None)
    return True


GLib.io_add_watch(sys.stdin, GLib.IO_IN | GLib.IO_HUP, order)
window.connect("destroy", Gtk.main_quit)
window.show_all()
say(event="shown")
Gtk.main()
