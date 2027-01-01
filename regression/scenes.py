"""Scenarios played in a real window with a real mouse and keyboard. SCENARIOS.md says what each one is for.

Each function gets a fresh window. It leaves pictures behind, and those need somebody to look at them after a
change to how things look: the checks here read the notes file, they can't see.
"""
import pathlib
import json
import shutil
import subprocess


def words(w):
    return [r[0] for r in w.ask("SELECT b.text FROM blocks b JOIN notes n ON n.id = b.note WHERE b.text <> '' ORDER BY n.created, n.rowid, b.pos")]


def written(w, want):
    w.until(lambda: words(w) == want, f"{want!r} in the notes file, which has {words(w)!r}")


def write_note(w, title, *lines):
    # `words` puts notes in the order they were made, which the file knows to the second.
    import time
    while int(time.time()) == getattr(w, "wrote_at", 0):
        time.sleep(0.05)
    w.wrote_at = int(time.time())
    w.do("key ctrl n", "wait .3", f"type {title}")
    for x in lines:
        w.do("key enter", f"type {x}")


def write_close_reopen(w):
    assert '"app_id": "com.usesandstone.Sandstone"' in w.tree(), "the desktop doesn't know which app this is"
    w.picture("empty")
    write_note(w, "Site visit, Thursday", "Two of the windows are already out.")
    w.picture("typing")
    w.close()
    assert words(w) == ["Site visit, Thursday", "Two of the windows are already out."], words(w)
    w.start()
    w.picture("reopened")


def killed_while_typing(w):
    write_note(w, "Kept", "This line was finished a while ago.")
    w.do("wait 1.4")
    w.crash()
    written(w, ["Kept", "This line was finished a while ago."])
    w.start()
    w.picture("after")


def mouse_makes_a_note(w):
    write_note(w, "First", "words")
    w.do("click 203 68", "wait .3", "type From the button", "wait .8")
    w.until(lambda: "From the button" in words(w), "the new note")


def first_page(w):
    w.picture("hello")
    w.do("key tab", "key tab", "key enter", "wait .4")
    w.picture("import")
    # By keys: with a server the page has a line more, and the button stands higher.
    w.do("key esc", "wait .3", "key shift Tab", "key enter", "wait .3", "type From the first page", "wait .8")
    w.picture("wrote")
    written(w, ["From the first page"])


def markdown_keys(w):
    write_note(w, "Shapes", "# Heading", "- one", "two")
    w.do("key enter", "key enter", "type [] buy tape", "wait .8", "move 900 600", "wait .5")
    w.picture("blocks")
    written(w, ["Shapes", "Heading", "one", "two", "buy tape"])


def search_finds_and_opens(w):
    write_note(w, "Harbour", "The crane arrives on Monday.")
    write_note(w, "Recipes", "Leek soup.")
    w.do("key ctrl k", "wait .3", "type crane", "wait .5")
    w.picture("found")
    w.do("key enter", "wait .5", "click 640 105", "key end", "type  crane", "wait .8")
    w.picture("opened")
    assert "Harbour crane" in words(w), words(w)


def undo_and_redo(w):
    write_note(w, "Undo", "first")
    w.do("wait 1.2", "type  second", "wait .7")
    written(w, ["Undo", "first second"])
    w.do("key ctrl z", "wait .8")
    written(w, ["Undo", "first"])
    w.do("key ctrl shift z", "wait .8")
    written(w, ["Undo", "first second"])


def small_and_large(w):
    write_note(w, "Any size", "The page stays readable.")
    w.do("move 700 600", "wait .5")
    for x, y in ((700, 560), (1920, 1080)):
        w.resize(x, y)
        w.picture(f"{x}x{y}")


def _prefs(w):
    r = w.ask("SELECT value FROM settings WHERE key = 'prefs'")
    return dict(x.split(" ", 1) for x in r[0][0].splitlines()) if r else {}


def themes_in_a_window(w):
    write_note(w, "Colours", "The page wears whatever is chosen.")
    w.do(f"click 202 {w.size[1] - 22}", "wait .5")
    w.picture("open")
    w.do("type harb", "wait .3")
    w.picture("looking")
    w.do("key enter", "wait .3", "key esc", "wait .8")
    w.picture("harbour")
    # Whether it still follows the computer depends on the computer: only a choice for its own side leaves that on.
    w.until(lambda: _prefs(w).get("dark") == "harbour" and _prefs(w)["mode"] != "light", "Harbour in the settings")
    w.do("type !", "wait .8")
    written(w, ["Colours", "The page wears whatever is chosen.!"])


def page_settings(w):
    write_note(w, "Type", "Serif for this one, and large.")
    x = w.size[0] - 114
    w.do(f"click {x} 32", "wait .4")
    w.picture("menu")
    # Serif, larger, Wide and Dark, by their places under the button.
    right = x + 16
    w.do(f"click {right - 154} 108", f"click {right - 25} 179", f"click {right - 187} 179", f"click {right - 54} 345", "wait .4", "key esc", "wait .5")
    w.picture("changed")
    w.until(lambda: {k: _prefs(w).get(k) for k in ("face", "size", "wide", "mode")} == {"face": "serif", "size": "17", "wide": "yes", "mode": "dark"}, "the four choices in the settings")
    w.close()
    w.start()
    w.picture("restarted")


def tag_and_date(w):
    write_note(w, "Quote", "Valid for 30 days.")
    w.do("click 667 147", "wait .4", "type Site Visit", "wait .2")
    w.picture("tag")
    w.do("key enter", "wait .4")
    w.until(lambda: w.ask("SELECT tags FROM notes") == [("site-visit",)], "the tag in the notes file")
    w.do("type Call.", "wait .8")
    written(w, ["Quote", "Valid for 30 days.Call."])
    # The + is after the tag now.
    w.do("click 740 147", "wait .4")
    w.picture("plus")
    w.do("click 870 235", "wait .4", "key ctrl a", "type tomorrow", "key tab", "type 9:30", "wait .2")
    w.picture("date")
    w.do("key enter", "wait .8")
    import time
    today = int((time.time() - (time.altzone if time.localtime().tm_isdst else time.timezone)) // 86400)
    w.until(lambda: w.ask("SELECT day, minute FROM notes") == [(today + 1, 570)], "tomorrow at 9:30 in the notes file")
    w.close()
    w.start()
    w.picture("restarted")


def link_two_notes(w):
    write_note(w, "Glass quote", "Valid for 30 days.")
    write_note(w, "Facade", "Waiting for the [[gla")
    w.do("wait .3")
    w.picture("menu")
    w.do("key enter", "type , due Monday.", "wait .8")
    written(w, ["Glass quote", "Valid for 30 days.", "Facade", "Waiting for the Glass quote, due Monday."])
    # The link is about 200 points into the line under the title.
    w.do("move 716 201", "wait .3")
    w.picture("over")
    w.do("click 716 201", "wait .6")
    w.picture("mentioned")
    w.do("click 640 105", "key end", "type  two", "wait .8", "click 608 380", "wait .6")
    w.picture("renamed")
    w.do("click 1000 201", "key end", "type  Good.", "wait .8")
    written(w, ["Glass quote two", "Valid for 30 days.", "Facade", "Waiting for the Glass quote two, due Monday. Good."])


def _installed(w):
    """Installs this version with the line people paste, into a home of its own, and opens it."""
    from releases import Releases
    w.close()
    home = w.dir / "home"
    home.mkdir()
    site = Releases(w.dir / "site")
    (w.dir / "site/releases/latest.json").write_text("{}")
    w.env = {k: v for k, v in w.env.items() if not k.startswith("XDG_") or k == "XDG_RUNTIME_DIR"} | {"HOME": str(home)}
    w.extra = {"SANDSTONE_RELEASES": f"{site.place}/releases/latest.json"}
    said = site.install(w.env)
    assert "is in the menu" in said, said
    found = [p for p in home.rglob("bin/sandstone") if p.is_file() and not p.is_symlink()]
    assert len(found) == 1, found
    w.exe = str(found[0])
    _in_the_menu(home)
    return site


def _in_the_menu(home):
    """Its icon and its name are there, for everybody and not only for developers, with a quick note that starts."""
    entry = (home / ".local/share/applications/com.usesandstone.Sandstone.desktop").read_text()
    icon = next(l[5:] for l in entry.splitlines() if l.startswith("Icon="))
    there = sorted(p.parent.parent.name for p in (home / ".local/share/icons/hicolor").rglob(f"{icon}.png"))
    assert there == ["128x128", "256x256", "48x48", "512x512"], f"the icon {icon} is there in {there}"
    assert "Categories=Office;" in entry and "Development" not in entry, entry
    quick = entry.split("[Desktop Action quick]")[1]
    assert "bin/sandstone --quick" in quick, entry
    if check := shutil.which("desktop-file-validate"):
        f = home / "check.desktop"
        f.write_text(entry)
        said = subprocess.run([check, f], capture_output=True, text=True)
        assert said.returncode == 0, said.stdout
    lies = [p.name for p in home.rglob("share/licences/*")]
    assert sorted(lies) == ["LICENSE", "licences.txt"], f"the licences are {lies}"


def _version(w):
    return subprocess.run([w.exe, "--version"], capture_output=True, text=True).stdout.split()[1]


def updates_when_asked(w):
    from releases import NEXT, NOW
    site = _installed(w)
    assert _version(w) == NOW
    site.pack(NEXT)
    site.announce(NEXT)
    w.start()
    write_note(w, "Before the update", "These words stay.")
    w.until(lambda: list((w.dir / "home/.cache/sandstone/updates").rglob("ready-*")) or None, "the new version, fetched", 25)
    w.do("wait .6")
    w.picture("ready")
    w.do(f"click 60 {w.size[1] - 22}")
    w.until(lambda: _version(w) == NEXT, "the new version in place", 20)
    w.app.wait(10)
    w.until(lambda: _running(w), "the new version, open again", 15)
    w.until(lambda: w.ask("SELECT count(*) FROM notes") == [(1,)], "the note")
    import time
    time.sleep(1.5)
    w.picture("after")
    entry = w.dir / "home/.local/share/applications/com.usesandstone.Sandstone.desktop"
    time.sleep(3)
    w.until(lambda: "Office" in entry.read_text(), "its place in the menu", 15)
    _in_the_menu(w.dir / "home")
    written(w, ["Before the update", "These words stay."])
    _stop(w)


def _running(w):
    import os
    from pathlib import Path
    out = []
    for p in Path("/proc").glob("[0-9]*"):
        try:
            if os.readlink(p / "exe") == w.exe and int(p.name) != w.app.pid:
                out.append(int(p.name))
        except OSError:
            pass
    return out


def _stop(w):
    """Stops the copy that the update started, which is known by the folder of this scenario."""
    import os, signal
    for pid in _running(w):
        os.kill(pid, signal.SIGTERM)


def updates_when_closed(w):
    from releases import NEXT
    site = _installed(w)
    site.pack(NEXT)
    site.announce(NEXT)
    w.start()
    w.until(lambda: list((w.dir / "home/.cache/sandstone/updates").rglob("ready-*")) or None, "the new version, fetched", 25)
    w.do("wait .6")
    write_note(w, "Closing", "Written just before.")
    w.close()
    w.until(lambda: _version(w) == NEXT, "the new version in place", 20)
    w.start()
    written(w, ["Closing", "Written just before."])
    w.picture("after")


def refuses_a_version_without_our_signature(w):
    from releases import NEXT, NOW
    site = _installed(w)
    site.pack(NEXT)
    site.announce(NEXT)
    f = w.dir / "site/releases/latest.json"
    # The same list with another file behind it, as somebody else would make it.
    import json
    m = json.loads(f.read_text())
    m["release"]["targets"]["linux-x64-zst"]["sha256"] = "0" * 64
    f.write_text(json.dumps(m))
    w.start()
    w.do("wait 2", "key ctrl k", "wait .3", "type check for", "wait .3", "key enter", "wait 2")
    w.picture("said")
    w.do("wait 2")
    assert not list((w.dir / "home/.cache/sandstone/updates").rglob("ready-*")), "it was fetched"
    w.close()
    assert _version(w) == NOW


def close_while_typing(w):
    # Several times, because whether the last letter is still on its way is a matter of luck.
    for i in range(6):
        write_note(w, "Closing", f"The last letter is {i}.")
        w.close()
        assert words(w)[-1] == f"The last letter is {i}.", words(w)[-1]
        w.start()


def pictures(w):
    """A picture from the clipboard of the hidden screen, which has nothing to do with the real one."""
    from window import APP
    photo = APP / "tests/data/pictures/harbour.jpg"
    png = w.dir / "harbour.png"
    subprocess.run(["magick", str(photo), "-resize", "900x", str(png)], check=True)
    write_note(w, "Harbour Tower", "The bronze screen stays.")
    with png.open("rb") as f:
        subprocess.run(["wl-copy", "--type", "image/png"], stdin=f, env=w.env, check=True)
    w.do("key ctrl v")
    kinds = lambda: [k.split(" ")[0] + " " + k.split(" ")[-1] if k.startswith("picture") else k for (k,) in w.ask("SELECT kind FROM blocks ORDER BY pos")]
    w.until(lambda: kinds() == ["title", "text", "picture page", "text"], f"the picture in the notes file, which has {kinds()}")
    w.do("type Below it.", "wait .8", "move 900 700", "wait .6")
    w.picture("pasted")
    assert w.ask("SELECT size FROM files") == [(png.stat().st_size,)], "the file is kept as it came"
    w.do("click 900 420", "wait .5")
    w.picture("picked")
    w.do("key c")
    assert "Below it." in words(w) and "c" not in words(w), "a letter went into the words"
    w.close()
    w.start()
    w.do("wait .8")
    w.picture("reopened")
    w.do("click 900 420", "wait .3", "key backspace", "wait .9")
    w.picture("removed")
    w.until(lambda: kinds() == ["title", "text", "text"], f"the picture out of the notes file, which has {kinds()}")
    w.close()
    w.start()
    w.until(lambda: w.ask("SELECT count(*) FROM files") == [(0,)], "the file that no note shows, gone")


def table(w):
    write_note(w, "Coffee machine settings", "New beans.")
    w.do("key enter", "type /tab", "wait .3", "key enter", "wait .3", "type Setting", "key tab", "type Value")
    for a, b in (("Dose", "18 g"), ("Time", "28 s"), ("Water", "93")):
        w.do("key tab", f"type {a}", "key tab", f"type {b}")
    w.do("wait .8")
    want = ["Coffee machine settings", "New beans.", "Setting", "Value", "Dose", "18 g", "Time", "28 s", "Water", "93"]
    written(w, want)
    w.do("move 900 700", "wait .5")
    w.picture("filled")
    # Out of the table, and back in with the mouse, beside the words of a cell.
    w.do("key enter", "type Descale in February.", "wait .8")
    written(w, want + ["Descale in February."])
    w.close()
    w.start()
    written(w, want + ["Descale in February."])
    w.picture("reopened")


def find_in_note(w):
    write_note(w, "Harbour", "The crane arrives on Monday.")
    w.do("key enter", "type Nothing here.", "key enter", "type Another crane on Friday.", "wait .3")
    w.do("key ctrl f", "wait .4", "type crane", "wait .4")
    w.picture("found")
    w.do("key enter", "wait .3", "key esc", "wait .4", "type s", "wait .8")
    w.picture("closed")
    got = words(w)
    # The caret was after the last one, so it began at the top, went one on, and the letter landed there.
    written(w, ["Harbour", "The crane arrives on Monday.", "Nothing here.", "Another cranes on Friday."])


def file_in_a_note(w):
    write_note(w, "Permit", "From the city.")
    lease = w.dir / "Lease 2026.pdf"
    lease.write_bytes(b"%PDF-1.4 " + b"x" * 40_000)
    subprocess.run(["wl-copy", "--type", "text/uri-list"], input=lease.as_uri().encode() + b"\r\n", env=w.env, check=True)
    w.do("key enter", "key ctrl v", "wait .6", "type Signed on Monday.", "wait .8")
    written(w, ["Permit", "From the city.", "Lease 2026", "Signed on Monday."])
    w.picture("added")
    assert w.ask("SELECT size FROM files") == [(40_009,)], w.ask("SELECT size FROM files")
    w.close()
    w.start()
    w.picture("reopened")
    written(w, ["Permit", "From the city.", "Lease 2026", "Signed on Monday."])
    # The clean-up at the start leaves it alone.
    w.do("wait 1.5")
    assert w.ask("SELECT size FROM files") == [(40_009,)], w.ask("SELECT size FROM files")


def look_into_files(w):
    write_note(w, "Permit", "From the city.")
    files = pathlib.Path(__file__).resolve().parent.parent / "tests/data/files"
    for name in ["lease.docx", "clip.mp4"]:
        subprocess.run(["wl-copy", "--type", "text/uri-list"], input=(files / name).as_uri().encode() + b"\r\n", env=w.env, check=True)
        w.do("key enter", "key ctrl v", "wait .6", "key up", "wait .2", "key ctrl o", "wait 1")
        w.picture(name.split(".")[0])
        if name == "clip.mp4":
            # The film moves, so what is on the screen is another picture each time.
            w.do("key space", "wait .5")
            w.picture("playing")
            w.do("wait .5")
            w.picture("later")
        w.do("key esc", "wait .3", "key down", "wait .2")
    written(w, ["Permit", "From the city.", "lease", "clip"])


def move_a_line(w):
    write_note(w, "Harbour", "First.")
    w.do("key enter", "type Second.", "key enter", "type Third.", "wait .8", "move 700 205", "wait .4")
    w.picture("handle")
    w.do("key alt shift up", "wait .8")
    written(w, ["Harbour", "First.", "Third.", "Second."])
    w.do("drag 549 201 549 299", "wait .8")
    w.picture("moved")
    written(w, ["Harbour", "Third.", "Second.", "First."])


def older_versions(w):
    import sqlite3
    write_note(w, "Harbour", "The stair stays.")
    written(w, ["Harbour", "The stair stays."])
    w.close()
    # Two hours go by.
    c = sqlite3.connect(w.db)
    c.execute("UPDATE notes SET created = created - 7200, edited = edited - 7200")
    c.commit()
    c.close()
    w.start()
    w.do("click 1000 213", "wait .2", "key end", "key enter", "type The roof goes.", "wait .8")
    written(w, ["Harbour", "The stair stays.", "The roof goes."])
    assert w.ask("SELECT count(*) FROM versions") == [(1,)]
    w.do("click 1210 32", "wait .5")
    w.picture("now")
    w.do("key left", "wait .5")
    w.picture("older")
    w.do("key esc", "wait .3", "type Soon.", "wait .8")
    written(w, ["Harbour", "The stair stays.", "The roof goes.Soon."])


def move_a_folder(w):
    def shelf():
        return w.ask("SELECT f.name, p.name FROM folders f LEFT JOIN folders p ON p.id = f.parent ORDER BY f.pos")
    write_note(w, "Harbour", "First.")
    w.do("click 80 280", "wait .4", "type Work", "key enter", "wait .8")
    w.until(lambda: shelf() == [("Work", None)], "the folder")
    w.do("move 100 252", "wait .3", "click 206 252", "wait .4", "type Home", "key enter", "wait .8")
    w.until(lambda: shelf() == [("Work", None), ("Home", None)], f"two folders, not {shelf()}")
    w.picture("two")
    # Home above Work, then into it.
    w.do("move 90 313", "hold", "move 90 301", "move 90 271", "wait .4")
    w.picture("line")
    w.do("letgo", "wait .6")
    w.until(lambda: shelf() == [("Home", None), ("Work", None)], f"Home first, not {shelf()}")
    w.do("move 90 281", "hold", "move 90 296", "move 90 313", "wait .4")
    w.picture("into")
    w.do("letgo", "wait .6")
    w.until(lambda: sorted(shelf()) == [("Home", "Work"), ("Work", None)], f"Home in Work, not {shelf()}")
    w.picture("in")


def quick_note(w):
    notes = lambda: [t for (t,) in w.ask("SELECT title FROM notes ORDER BY created, rowid")]
    write_note(w, "Harbour", "First.")
    w.do("key alt q", "wait .4", "type Ask Ines", "key enter", "type About the ladder.", "wait .3")
    w.picture("box")
    w.do("key ctrl enter", "wait .6")
    w.picture("saved")
    w.until(lambda: sorted(notes()) == ["Ask Ines", "Harbour"], f"both notes, not {notes()}")
    # The keyboard is back in the open note.
    w.do("type  And more.", "wait .8")
    assert "First. And more." in words(w), words(w)
    # As if from another app.
    w.again("--quick")
    w.until(lambda: '"name": "Quick note"' in w.tree(), "the small window")
    w.do("wait .6")
    w.do("type From outside", "wait .3")
    w.picture("window")
    w.do("key ctrl enter")
    w.until(lambda: '"name": "Quick note"' not in w.tree(), "the small window gone")
    w.until(lambda: "From outside" in notes(), f"the third note, not {notes()}")
    w.picture("after")


def no_mouse(w):
    for t in ("Lighthouse", "Harbour"):
        write_note(w, t, "First.")
    pinned = lambda: [t for (t,) in w.ask("SELECT title FROM notes WHERE pinned = 1")]
    w.do("key esc", "wait .2", "key f", "wait .4")
    w.picture("letters")
    w.do("key esc", "key j", "wait .3", "key p")
    w.until(lambda: pinned() == ["Lighthouse"], f"Lighthouse on top, not {pinned()}")
    w.do("key g", "wait .7")
    w.picture("next")
    w.do("key i", "wait .3", "type ?", "wait .5")
    w.picture("window")
    # Down to Pin or unpin, and another key for it.
    w.do("type pin or", "wait .3", *["key tab"] * 9, "wait .2", "key enter", "wait .3")
    w.picture("waits")
    w.do("key z", "wait .4")
    w.picture("changed")
    w.close()
    w.start()
    w.do("wait .5", "key g", "key g", "wait .3", "key z")
    w.until(lambda: pinned() == [], f"nothing on top, not {pinned()}")
    w.do("key i", "wait .2", "type Hello ")
    w.until(lambda: any("Hello" in x for x in words(w)), "Hello in the file")


def vim_keys(w):
    write_note(w, "Harbour", "one two three")
    # Turned on with the search box, as anything can be.
    w.do("key ctrl k", "wait .4", "type vim", "wait .4", "key enter", "wait .5", "key g", "key g", "key j", "wait .3")
    w.picture("normal")
    w.do("type wcwfour", "wait .3")
    w.picture("insert")
    w.do("key esc", "wait .2", "type yyp", "wait .5", "type 0viw", "wait .4")
    w.picture("visual")
    w.do("type d", "wait .3", "type u", "wait .3", "type kdw", "wait .8")
    w.until(lambda: any("four three" in x and "one four three" in x for x in words(w)), f"both lines, not {words(w)}")
    # A real clipboard, and another app's words in it.
    w.do("type yiw", "wait .5", "type A ", "key esc", "type p", "wait .8")
    w.until(lambda: any("four three four" in x for x in words(w)), f"the word at the end, not {words(w)}")
    w.picture("after")
    # Without the text the letters are the app's.
    w.do("key esc", "wait .2", "key p", "wait .5")
    w.until(lambda: w.ask("SELECT pinned FROM notes") == [(1,)], "a pinned note")
    w.close()
    w.start()
    w.do("wait .5", "key i", "wait .3", "key g", "key g", "wait .2", "type dd", "wait .8")
    w.until(lambda: w.ask("SELECT title FROM notes") == [("",)], "Vim still on after a restart")


def wider_sidebars(w):
    write_note(w, "Harbour", "First.")
    setting = lambda: w.ask("SELECT value FROM settings WHERE key = 'widths'")
    w.do("wait .8", "move 228 400", "wait .4")
    w.picture("edge")
    w.do("drag 228 400 300 400", "wait .4", "drag 604 500 520 500", "wait .4")
    w.picture("moved")
    w.until(lambda: setting() == [("300 220",)] or setting() == [("300 230",)], f"the widths, not {setting()}")
    w.close()
    w.start()
    w.do("wait .5")
    w.picture("again")
    w.do("click 300 400 left 2", "wait .5")
    w.picture("usual")
    w.until(lambda: setting() == [("228 230",)], f"the usual sidebar, not {setting()}")


def one_copy(w):
    write_note(w, "Harbour", "First.")
    w.again()
    w.do("wait .5")
    assert w.tree().count('"name": "Sandstone"') == 1, "a second window opened"
    w.do("type  Still here.", "wait .8")
    assert "First. Still here." in words(w), words(w)
    # After a crash the next one isn't kept out.
    w.crash()
    w.start()
    w.do("wait .4")
    assert w.tree().count('"name": "Sandstone"') == 1


def two_spaces(w):
    notes = lambda: w.ask("SELECT n.title, s.name, f.name FROM notes n LEFT JOIN spaces s ON s.id = n.space LEFT JOIN folders f ON f.id = n.folder ORDER BY n.created")
    write_note(w, "Harbour", "First.")
    # New space, from the menu at the top.
    w.do("wait .5", "click 100 27", "wait .4", "click 100 112", "wait .4", "type Studio", "wait .3")
    w.picture("name")
    w.do("key enter", "wait .6")
    w.picture("empty")
    write_note(w, "Permit", "Second.")
    w.do("wait .8")
    w.until(lambda: notes() == [("Harbour", None, None), ("Permit", "Studio", None)], f"a note in each, not {notes()}")
    # Everything, from the menu at the top.
    w.do("click 100 27", "wait .4")
    w.picture("menu")
    w.do("click 100 70", "wait .5")
    w.picture("everything")
    w.close()
    w.start()
    w.do("wait .5")
    w.picture("again")


def empty_the_trash(w):
    write_note(w, "Harbour", "First.")
    write_note(w, "Permit", "Second.")
    w.do("wait .8", "click 1246 32", "wait .4", "click 1160 341", "wait .8")
    w.until(lambda: w.ask("SELECT title FROM notes WHERE trashed IS NOT NULL") == [("Permit",)], "Permit in the Trash")
    # Trash is under the apps.
    w.do("click 60 500", "wait .5")
    w.picture("trash")
    w.do("click 490 32", "wait .5")
    w.picture("deleted")
    assert w.ask("SELECT count(*) FROM notes") == [(2,)], "it is on the disk while there is an Undo"
    w.do("wait 10.2")
    w.until(lambda: w.ask("SELECT title FROM notes") == [("Harbour",)], "Permit gone")
    assert w.ask("SELECT count(*) FROM blocks WHERE text = 'Second.'") == [(0,)]


def web_page(w):
    write_note(w, "Harbour", "The stair stays.")
    w.do("wait .8", "click 1246 32", "wait .4", "click 1160 202", "wait .6")
    w.picture("page")
    w.do("type lost", "key esc", "wait .4", "type  Found.", "wait .8")
    w.picture("back")
    written(w, ["Harbour", "The stair stays. Found."])


def drag_to_folder(w):
    write_note(w, "Harbour", "First.")
    w.do("click 80 287", "wait .4", "type Work", "key enter", "wait .8", "click 60 179", "wait .4", "move 380 130", "hold", "move 300 150", "move 90 287", "wait .4")
    w.picture("over")
    w.do("letgo", "wait .8")
    w.picture("moved")
    w.until(lambda: w.ask("SELECT f.name FROM notes n JOIN folders f ON f.id = n.folder") == [("Work",)], "the note in its folder")


def a_board(w):
    # A card in the first column, then dragged to the third.
    w.do("key esc", "wait .3", "type gk", "wait .5", "type n", "wait .5", "type Harbour", "key enter", "wait .9")
    w.until(lambda: w.ask("SELECT title, status FROM notes WHERE title = 'Harbour'") == [("Harbour", "ideas")], "the note in the first column")
    w.do("key esc", "wait .3", "type gk", "wait .6")
    w.picture("board")
    w.do("move 330 120", "hold", "move 400 140", "move 880 130", "wait .4")
    w.picture("over")
    w.do("letgo", "wait .9")
    w.picture("moved")
    w.until(lambda: w.ask("SELECT status FROM notes WHERE title = 'Harbour'") == [("review",)], "the card in Review")
    w.close()
    w.start()
    w.do("wait .5", "type gk", "wait .5")
    w.picture("again")


def a_board_in_a_note(w):
    # A card from the board of Kanban, moved on the board inside another note, and both there after a restart.
    w.do("key esc", "wait .3", "type gk", "wait .5", "type n", "wait .5", "type Harbour", "key enter", "wait .9")
    w.do("key ctrl n", "wait .4", "type Plan", "key enter", "type /board", "wait .3", "key enter", "wait .3", "type goes on", "wait .9")
    w.picture("in")
    w.until(lambda: w.ask("SELECT kind, text FROM blocks WHERE kind LIKE 'app%' OR text = 'goes on' ORDER BY pos") == [("app kanban 0", ""), ("text", "goes on")], "the board and the words under it")
    w.do("move 680 330", "hold", "move 700 340", "move 1000 330", "wait .4")
    w.picture("over")
    w.do("letgo", "wait .9")
    w.picture("moved")
    w.until(lambda: w.ask("SELECT status FROM notes WHERE title = 'Harbour'") == [("review",)], "the card in Review")
    w.close()
    w.start()
    w.do("wait .6")
    w.picture("again")


def a_task_in_the_window(w):
    w.do("key esc", "wait .3", "type gt", "wait .5", "type n", "wait .3", "type Buy screws", "key enter", "type Call Ana", "key enter", "wait .9")
    w.picture("added")
    w.until(lambda: w.ask("SELECT b.kind, b.text FROM blocks b JOIN notes n ON n.id = b.note WHERE n.title = 'My tasks' ORDER BY b.pos") ==
            [("title", "My tasks"), ("todo 0", "Buy screws"), ("todo 0", "Call Ana")], "a note with both")
    w.do("key esc", "wait .3", "type x", "wait .9")
    w.picture("ticked")
    w.until(lambda: w.ask("SELECT kind FROM blocks WHERE text = 'Buy screws'") == [("done 0",)], "the first one ticked")


def another_calendar(w):
    # Something here answers as Google does. An event of today becomes a note, and is still there after a restart.
    import datetime, http.server, threading
    today = datetime.date.today()
    body = ("BEGIN:VCALENDAR\r\nVERSION:2.0\r\nX-WR-CALNAME:Work\r\nBEGIN:VEVENT\r\nUID:1\r\n"
            f"DTSTART;VALUE=DATE:{today:%Y%m%d}\r\nSUMMARY:Site visit\r\nLOCATION:14 Harbour Street\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n").encode()

    class Google(http.server.BaseHTTPRequestHandler):
        def do_GET(self):
            self.send_response(200)
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)

        def log_message(self, *a):
            pass

    door = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Google)
    threading.Thread(target=door.serve_forever, daemon=True).start()
    try:
        w.do("key esc", "wait .3", "key ctrl k", "wait .4", "type Add a calendar", "wait .5", "key enter", "wait .5")
        w.picture("window")
        w.do(f"type http://127.0.0.1:{door.server_port}/work.ics", "key enter", "wait .9")
        w.until(lambda: w.ask("SELECT name, length(body) FROM calendars") == [("Work", len(body))], "the calendar on the disk")
        w.close()
        w.start()
        w.do("key esc", "wait .3", "type gc", "wait .7")
        w.picture("month")
        # The first thing that is coming up, on every day of the year. A program with a server has a line more above it.
        w.do(f"click 1102 {248 if w.has_server() else 218}", "wait .5")
        w.picture("event")
        w.do("key tab", "key enter", "wait 1.2")
        w.picture("note")
        written(w, ["Site visit", "At 14 Harbour Street"])
    finally:
        door.shutdown()


def a_canvas(w):
    # Two shapes, one dragged away from the other, and still there after a restart.
    w.do("key esc", "wait .3", "type gv", "wait .5")
    w.picture("offered")
    w.do("key enter", "wait .5", "type gv", "wait .5", "type s", "wait .4", "type redis", "key enter", "wait .3", "type worker", "key enter", "wait .3", "key esc", "wait .4")
    w.picture("made")
    kinds = lambda: [json.loads(d) for (d,) in w.ask("SELECT data FROM things ORDER BY pos")]
    w.until(lambda: len(kinds()) == 3, "two shapes and an arrow on the disk")
    was = kinds()
    w.do("key 0", "wait .4")
    w.picture("fits")
    w.do("move 846 412", "hold", "move 850 440", "move 860 560", "wait .3")
    w.picture("over")
    w.do("letgo", "wait .9")
    w.picture("moved")
    w.until(lambda: kinds() != was, "the shape in its new place")
    was = kinds()
    w.close()
    w.start()
    w.do("wait .5", "type gv", "wait .6")
    w.picture("again")
    assert kinds() == was


class _Agent:
    """What an agent does: it starts `sandstone mcp` and speaks with it in lines of JSON."""

    def __init__(self, w, **env):
        self.p = subprocess.Popen([w.exe, "mcp", "claude"], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True,
                                  env=w.env | {"SANDSTONE_DB": str(w.db)} | env)
        self.n = 0
        assert self.ask("initialize", protocolVersion="2025-06-18", capabilities={}, clientInfo={"name": "claude-code", "version": "2"})["result"]["protocolVersion"] == "2025-06-18"

    def say(self, method, **params):
        self.n += 1
        self.p.stdin.write(json.dumps({"jsonrpc": "2.0", "id": self.n, "method": method, "params": params}) + "\n")
        self.p.stdin.flush()

    def hear(self):
        while "id" not in (m := json.loads(self.p.stdout.readline())):
            pass
        assert m["id"] == self.n, m
        return m

    def ask(self, method, **params):
        self.say(method, **params)
        return self.hear()

    def call(self, tool, **args):
        r = self.ask("tools/call", name=tool, arguments=args)["result"]
        return r["content"][0]["text"], r["isError"]

    def end(self):
        self.p.stdin.close()
        assert self.p.wait(5) == 0


def an_agent(w):
    write_note(w, "Harbour", "The crane arrives on Monday.")
    w.do("wait .9")
    a = _Agent(w, SANDSTONE_NO_START="1")
    tools = [t["name"] for t in a.ask("tools/list")["result"]["tools"]]
    assert "notes_write" in tools and "canvas_read" not in tools, tools
    says, bad = a.call("notes_search", words="crane")
    assert bad and "may not see anything" in says, says
    w.picture("here")
    w.do("key esc", "wait .3", "type ge", "wait .5", "click 1026 235", "wait .4")
    w.picture("chosen")
    says, bad = a.call("notes_search", words="crane")
    assert not bad and "Harbour" in says, says
    a.say("tools/call", name="notes_write", arguments={"note": "Harbour", "append": "It leaves on Friday.", "why": "You told me when it goes."})
    w.do("wait 1")
    w.picture("asks")
    assert words(w) == ["Harbour", "The crane arrives on Monday."], "nothing happens before the yes"
    w.do(f"click {w.size[0] - 68} {w.size[1] - 54}")
    assert not a.hear()["result"]["isError"]
    written(w, ["Harbour", "The crane arrives on Monday.", "It leaves on Friday."])
    w.do("wait .3")
    w.picture("did")
    w.close()
    assert "isn't open" in a.call("folders_list")[0]
    a.end()
    # One that may start the app does.
    w.app = None
    a = _Agent(w)
    says, bad = a.call("notes_read", notes=["Harbour"])
    assert not bad and "It leaves on Friday." in says, says
    a.end()
    w.until(lambda: "com.usesandstone.Sandstone" in w.tree(), "the window the agent opened")
    w.do("wait .4")
    w.picture("opened")
    w.close()


class _Chooser:
    """The desktop's window for choosing files, which writes down what it is asked and answers at once."""

    def __init__(self, w):
        import sys
        from window import HERE
        self.w, self.told, self.answer = w, w.dir / "told", w.dir / "answer"
        self.told.write_text("")
        self.answer.write_text("")
        self.bus = subprocess.Popen(["dbus-daemon", "--session", "--nofork", "--nopidfile", "--print-address"], stdout=subprocess.PIPE, stderr=w.log, text=True, env=w.env)
        env = {"DBUS_SESSION_BUS_ADDRESS": self.bus.stdout.readline().strip()}
        self.desk = subprocess.Popen([sys.executable, str(HERE / "portal.py"), str(self.told), str(self.answer)], stdout=subprocess.PIPE, stderr=w.log, text=True, env=w.env | env)
        assert self.desk.stdout.readline() == "ready\n", (w.dir / "log").read_text()
        w.extra |= env

    def next(self, *files):
        self.answer.write_text("\n".join(f.as_uri() for f in files))
        self.told.write_text("")

    def asked(self):
        return json.loads(self.w.until(lambda: self.told.read_text().strip(), "the window for choosing files"))

    def end(self):
        for p in (self.desk, self.bus):
            p.kill()
            p.wait()


def the_window_for_files(w):
    w.close()
    c = _Chooser(w)
    try:
        w.start()
        vault = w.dir / "Vault"
        (vault / "Trips").mkdir(parents=True)
        (vault / "Trips" / "Lisbon.md").write_text("Pack light.")
        plain = w.dir / "Loose.md"
        plain.write_text("Only this one.")

        def bring(row, *files):
            c.next(*files)
            w.do("key ctrl k", "wait .3", "type Import notes", "wait .5", "key enter", "wait .5", *["key tab"] * row)
            w.picture(f"import-{row}")
            w.do("key enter")
            return c.asked()

        # Cancel leaves everything as it was.
        assert bring(2)["folder"]
        w.do("wait .5", "key esc", "wait .3")
        assert not w.ask("SELECT name FROM folders WHERE name LIKE 'From %'")
        got = bring(2, vault)
        assert got["how"] == "OpenFile" and got["folder"], got
        w.until(lambda: "Pack light." in words(w), "the note of the vault")
        w.do("wait .5", "key esc", "wait .3")
        got = bring(3, plain)
        assert got["how"] == "OpenFile" and got["many"] and not got["folder"], got
        w.until(lambda: "Only this one." in words(w), "the loose note")
        w.do("wait .5")
        w.picture("brought")
        # Out again.
        out = w.dir / "Out"
        out.mkdir()
        c.next(out)
        w.do("key esc", "wait .3", "key ctrl k", "wait .3", "type Export", "wait .5")
        w.picture("export")
        w.do("key enter")
        got = c.asked()
        assert got["folder"], got
        w.until(lambda: list(out.rglob("Lisbon*")), "the notes that went out")
    finally:
        c.end()


def counted_once(w):
    """A copy that we gave out, with a stand-in for the website: nothing before OK, one message after it, and closing never waits."""
    import json, threading, time
    from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
    got, hold = [], threading.Event()

    class Site(BaseHTTPRequestHandler):
        def do_POST(self):
            got.append((self.path, dict(self.headers), json.loads(self.rfile.read(int(self.headers["Content-Length"])))))
            if len(got) == 2:
                hold.wait(60)
            self.send_response(204)
            self.end_headers()

        def log_message(self, *a):
            pass

    site = ThreadingHTTPServer(("127.0.0.1", 0), Site)
    site.daemon_threads = True
    threading.Thread(target=site.serve_forever, daemon=True).start()
    write_note(w, "Counted", "These words stay here.")
    w.close()
    w.extra = {"SANDSTONE_COUNT": f"http://127.0.0.1:{site.server_port}/count", "DO_NOT_TRACK": ""}
    w.start()
    w.picture("notice")
    time.sleep(6)
    assert not got, got
    # OK is the left of the two buttons at the bottom of the sidebar.
    w.do(f"click 65 {w.size[1] - 70}")
    w.until(lambda: got, "the message", 15)
    assert got[0][0] == "/count" and got[0][2]["new"] is True and set(got[0][2]) == {"version", "system", "new", "week", "month", "notes", "minutes", "apps", "age"}, got
    w.until(lambda: "sent {" in dict(w.ask("SELECT key, value FROM settings")).get("counted", ""), "what was sent, kept here")
    w.close()
    w.start()
    w.do("wait 7")
    assert len(got) == 1, got
    w.close()
    # Yesterday was the last time, and now the site hangs. Closing doesn't wait for it.
    import sqlite3
    with sqlite3.connect(w.db) as db:
        db.execute("UPDATE settings SET value = ? WHERE key = 'counted'", (f"last {int(time.time() // 86400) - 1}\n",))
    db.close()
    w.start()
    w.until(lambda: len(got) == 2, "the next day", 15)
    began = time.monotonic()
    w.close()
    assert time.monotonic() - began < 4, "closing waited for the site"
    hold.set()
    w.start()
    written(w, ["Counted", "These words stay here."])
    site.shutdown()
