#!/usr/bin/env python3
"""A mouse and a keyboard for the hidden screen. Speaks Wayland directly, so nothing has to be installed.

Reads one command from each line of a pipe and stays connected, as a real device does:
  key ctrl shift k | type words | move x y | click x y [left|right|middle] [times] | down x y | up | drag x1 y1 x2 y2
  scroll x y lines | wait seconds
"""
import array, mmap, os, socket, struct, subprocess, sys, tempfile, time

W, H = 1280, 820
sock = socket.socket(socket.AF_UNIX)
sock.connect(os.path.join(os.environ["XDG_RUNTIME_DIR"], os.environ["WAYLAND_DISPLAY"]))
next_id, buf, names, done = 2, b"", {}, set()


def new():
    global next_id
    next_id += 1
    return next_id - 1


def s(t):
    b = t.encode() + b"\0"
    return struct.pack("<I", len(b)) + b + b"\0" * (-len(b) % 4)


def send(obj, op, body=b"", fd=None):
    m = struct.pack("<II", obj, (len(body) + 8) << 16 | op) + body
    sock.sendmsg([m], [(socket.SOL_SOCKET, socket.SCM_RIGHTS, array.array("i", [fd]))] if fd is not None else [])


def pump():
    global buf
    data = sock.recv(65536)
    if not data:
        sys.exit("the hidden screen is gone")
    buf += data
    while len(buf) >= 8:
        obj, x = struct.unpack_from("<II", buf)
        n, op = x >> 16, x & 0xFFFF
        if len(buf) < n:
            break
        body, buf = buf[8:n], buf[n:]
        if obj == 1 and op == 0:
            k, c, ln = struct.unpack_from("<III", body)
            sys.exit(f"Wayland error on {k}, code {c}: {body[12:12 + ln].decode()}")
        if obj == registry and op == 0:
            name, ln = struct.unpack_from("<II", body)
            names[body[8:7 + ln].decode()] = name
        if obj in waiting and op == 0:
            done.add(obj)


def settle():
    cb = new()
    waiting.add(cb)
    send(1, 0, struct.pack("<I", cb))
    while cb not in done:
        pump()


def bind(iface, version):
    i = new()
    send(registry, 0, struct.pack("<I", names[iface]) + s(iface) + struct.pack("<II", version, i))
    return i


waiting = set()
registry = new()
send(1, 1, struct.pack("<I", registry))
settle()
seat = bind("wl_seat", 5)
pointers = bind("zwlr_virtual_pointer_manager_v1", 1)
keyboards = bind("zwp_virtual_keyboard_manager_v1", 1)
pointer, keyboard = new(), None
send(pointers, 0, struct.pack("<II", seat, pointer))
keyboard = new()
send(keyboards, 0, struct.pack("<II", seat, keyboard))
keymap = subprocess.run(["xkbcli", "compile-keymap", "--layout", "us"], capture_output=True, check=True).stdout + b"\0"
f = tempfile.TemporaryFile()
f.write(keymap)
f.flush()
send(keyboard, 0, struct.pack("<II", 1, len(keymap)), f.fileno())
settle()

ROWS = {1: "\x1b1234567890-=\b\tqwertyuiop[]\n", 30: "asdfghjkl;'`", 43: "\\zxcvbnm,./"}
CODE = {c: first + i for first, row in ROWS.items() for i, c in enumerate(row)}
CODE[" "] = 57
SHIFTED = dict(zip('!@#$%^&*()_+{}:"~|<>?', "1234567890-=[];'`\\,./"))
NAMED = {"esc": 1, "backspace": 14, "tab": 15, "enter": 28, "space": 57, "home": 102, "up": 103, "pageup": 104, "left": 105,
         "right": 106, "end": 107, "down": 108, "pagedown": 109, "delete": 111, **{f"f{i}": 58 + i for i in range(1, 11)}}
MODS = {"shift": (42, 1), "ctrl": (29, 4), "alt": (56, 8), "super": (125, 64)}
BUTTON = {"left": 0x110, "right": 0x111, "middle": 0x112}


def ms():
    return int(time.monotonic() * 1000) & 0xFFFFFFFF


def press(code, on):
    send(keyboard, 1, struct.pack("<III", ms(), code, on))


def mods(held):
    send(keyboard, 2, struct.pack("<IIII", held, 0, 0, 0))


def key(*names):
    held = 0
    for m in names[:-1]:
        press(MODS[m][0], 1)
        held |= MODS[m][1]
        mods(held)
    k = names[-1].lower()
    code = NAMED.get(k) or CODE[k]
    press(code, 1)
    settle()
    time.sleep(0.012)
    press(code, 0)
    for m in reversed(names[:-1]):
        press(MODS[m][0], 0)
        held &= ~MODS[m][1]
        mods(held)
    settle()


def move(x, y):
    send(pointer, 1, struct.pack("<IIIII", ms(), int(float(x) * 10), int(float(y) * 10), W * 10, H * 10))
    send(pointer, 4)
    settle()
    time.sleep(0.02)


def button(b, on):
    send(pointer, 2, struct.pack("<III", ms(), BUTTON[b], on))
    send(pointer, 4)
    settle()
    time.sleep(0.03)


def click(x, y, b="left", times=1):
    move(x, y)
    for _ in range(int(times)):
        button(b, 1)
        button(b, 0)


def drag(x1, y1, x2, y2):
    x1, y1, x2, y2 = map(float, (x1, y1, x2, y2))
    move(x1, y1)
    button("left", 1)
    for i in range(1, 13):
        move(x1 + (x2 - x1) * i / 12, y1 + (y2 - y1) * i / 12)
    time.sleep(0.1)
    button("left", 0)


def scroll(x, y, lines):
    move(x, y)
    n = int(lines)
    for _ in range(abs(n)):
        step = 15 if n > 0 else -15
        send(pointer, 5, struct.pack("<I", 0))
        send(pointer, 7, struct.pack("<IIii", ms(), 0, step * 256, 1 if n > 0 else -1))
        send(pointer, 4)
        settle()
        time.sleep(0.02)


def typed(words):
    for c in words:
        if c.isupper() or c in SHIFTED:
            key("shift", SHIFTED.get(c, c.lower()))
        else:
            key(c)


def run(line):
    global W, H
    word, _, rest = line.partition(" ")
    a = rest.split()
    if word == "type":
        typed(rest)
    elif word == "screen":
        W, H = int(a[0]), int(a[1])
    elif word == "wait":
        time.sleep(float(a[0]))
    elif word == "down":
        move(*a[:2]); button("left", 1)
    elif word == "up":
        button("left", 0)
    else:
        {"key": key, "move": move, "click": click, "drag": drag, "scroll": scroll, "hold": lambda: button("left", 1), "letgo": lambda: button("left", 0)}[word](*a)


if __name__ == "__main__":
    print("ready", flush=True)
    for line in sys.stdin:
        line = line.rstrip("\n")
        if line:
            try:
                run(line)
                print("ok", flush=True)
            except (KeyError, TypeError, ValueError) as e:
                print(f"no: {line!r}: {e!r}", flush=True)
