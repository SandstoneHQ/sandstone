#!/usr/bin/env python3
"""Stands in for the desktop's window for choosing files, on a bus of its own.

  portal.py TOLD ANSWER   writes a line of JSON to TOLD for each time it is asked, and answers with what is in the file
                          ANSWER: a list of addresses, or nothing for Cancel
"""
import json, sys
from pathlib import Path

from gi.repository import Gio, GLib

told, answer = Path(sys.argv[1]), Path(sys.argv[2])
WANTS = Gio.DBusNodeInfo.new_for_xml("""<node><interface name="org.freedesktop.portal.FileChooser">
  <method name="OpenFile"><arg type="s" direction="in"/><arg type="s" direction="in"/><arg type="a{sv}" direction="in"/><arg type="o" direction="out"/></method>
  <method name="SaveFile"><arg type="s" direction="in"/><arg type="s" direction="in"/><arg type="a{sv}" direction="in"/><arg type="o" direction="out"/></method>
  <property name="version" type="u" access="read"/>
</interface></node>""").interfaces[0]


def asked(bus, sender, _path, _interface, method, args, call):
    _parent, title, options = args.unpack()
    at = f"/org/freedesktop/portal/desktop/request/{sender[1:].replace('.', '_')}/{options['handle_token']}"
    with told.open("a") as f:
        f.write(json.dumps({"how": method, "title": title, "folder": options.get("directory", False), "many": options.get("multiple", False),
                            "name": options.get("current_name")}) + "\n")
    call.return_value(GLib.Variant("(o)", (at,)))
    got = answer.read_text().split()
    say = GLib.Variant("(ua{sv})", (0 if got else 1, {"uris": GLib.Variant("as", got)} if got else {}))
    GLib.timeout_add(150, lambda: bus.emit_signal(sender, at, "org.freedesktop.portal.Request", "Response", say) and False)


def ready(bus, _name):
    bus.register_object("/org/freedesktop/portal/desktop", WANTS, asked, lambda *_: GLib.Variant("u", 4), None)


Gio.bus_own_name(Gio.BusType.SESSION, "org.freedesktop.portal.Desktop", 0, ready, lambda *_: print("ready", flush=True), lambda *_: sys.exit("no bus"))
GLib.MainLoop().run()
