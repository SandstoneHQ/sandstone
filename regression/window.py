"""Sandstone in a real window on a hidden screen, with a real mouse and keyboard.

Nothing shows on the desktop of the person at the computer, and their notes are never opened: every window
gets a notes file of its own in a folder that is thrown away.
"""
import os, shutil, signal, sqlite3, subprocess, sys, tempfile, time
from pathlib import Path

HERE = Path(__file__).resolve().parent
APP = HERE.parent


def patience():
    """How many times longer to wait. When another program keeps the graphics card busy, a window waits half a second
    for its turn to draw, and a person at that computer would wait too."""
    busy = []
    for _ in range(4):
        for f in Path("/sys/class/drm").glob("card*/device/gpu_busy_percent"):
            try:
                busy.append(int(f.read_text()))
            except (OSError, ValueError):
                pass
        time.sleep(0.05)
    return 2.5 if busy and sum(busy) / len(busy) > 60 else 1.0


class Window:
    def __init__(self, pictures, size=(1280, 820), scale=1, args=(), env=None):
        self.dir = Path(tempfile.mkdtemp(prefix="w-"))
        self.pictures = Path(pictures)
        self.pictures.mkdir(parents=True, exist_ok=True)
        self.size, self.args, self.db = size, list(args), self.dir / "notes.db"
        self.run = self.dir / "run"
        self.run.mkdir(mode=0o700)
        self.extra = env or {}
        self.longer = patience()
        self.exe = os.environ.get("SANDSTONE_BIN", str(APP / "target/debug/sandstone"))
        (self.dir / "config").write_text(
            f"output HEADLESS-1 resolution {size[0]}x{size[1]} scale {scale}\n"
            "default_border none\ndefault_floating_border none\n"
            f"exec sh -c 'echo $WAYLAND_DISPLAY > {self.dir}/display'\n")
        env = {k: v for k, v in os.environ.items() if k not in ("DISPLAY", "WAYLAND_DISPLAY", "SWAYSOCK", "SANDSTONE_SERVER", "SANDSTONE_KEY", "SANDSTONE_COUNT")}
        # A packed program that is played here is nobody who uses it.
        env |= {"XDG_RUNTIME_DIR": str(self.run), "DO_NOT_TRACK": "1"}
        self.log = open(self.dir / "log", "w")
        # Sway may give itself real-time priority, and Linux kills what has that and works for 0.2 s without a pause. On a busy
        # computer it does. Without new privileges it runs like any other program.
        self.sway = subprocess.Popen(["setpriv", "--no-new-privs", "sway", "-c", str(self.dir / "config")], stdin=subprocess.DEVNULL, stdout=self.log,
                                     stderr=self.log, env=env | {"WLR_BACKENDS": "headless", "WLR_LIBINPUT_NO_DEVICES": "1"},
                                     start_new_session=True)
        self.app = self.hands = None
        try:
            self.begin(env, size)
        except Exception:
            # Nobody has it yet, so nobody else would stop what it started.
            self.stop()
            shutil.rmtree(self.dir, ignore_errors=True)
            raise

    def has_server(self):
        """A packed program knows our server and offers to sign in. A build of a programmer has none."""
        return b"https://api.usesandstone.com" in Path(self.exe).read_bytes()

    def begin(self, env, size):
        d = self.dir / "display"
        self.until(lambda: d.exists() and d.read_text().strip(), "the hidden screen")
        self.env = env | {"WAYLAND_DISPLAY": d.read_text().strip()}
        self.hands = subprocess.Popen([sys.executable, str(HERE / "hands.py")], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                      stderr=self.log, text=True, env=self.env)
        assert self.hands.stdout.readline() == "ready\n", (self.dir / "log").read_text()
        self.do(f"screen {size[0]} {size[1]}")
        self.start()

    def rest(self, within=5.0):
        """Until the app has done what it was told: none of its threads wants the processor, five looks in a row. On a busy
        computer it gets its turn later than a wait that was long enough yesterday."""
        end, still = time.monotonic() + within, 0
        while still < 5 and time.monotonic() < end and self.app and self.app.poll() is None:
            try:
                states = [t.read_text().rsplit(") ", 1)[1][0] for t in Path(f"/proc/{self.app.pid}/task").glob("*/stat")]
            except (OSError, IndexError):
                states = ["R"]
            still = 0 if "R" in states or "D" in states else still + 1
            time.sleep(0.012)

    def said(self):
        """The last that the app wrote, without the lines of the hidden screen. When that is what stopped, the app only lost
        its window, and then its own lines are what matters."""
        lines = (self.dir / "log").read_text().splitlines()
        if (gone := self.sway.poll()) is not None:
            return f"the hidden screen stopped first, with {gone}:\n" + "\n".join(lines[-12:])
        return "\n".join([l for l in lines if "[sway/" not in l and "[wlr]" not in l][-12:])

    @staticmethod
    def until(ready, what, within=10.0):
        end = time.monotonic() + within
        while time.monotonic() < end:
            got = ready()
            if got:
                return got
            time.sleep(0.03)
        raise AssertionError(f"waited {within:.0f} s for {what}")

    def start(self):
        self.app = subprocess.Popen([self.exe, *self.args], stdin=subprocess.DEVNULL, stdout=self.log, stderr=self.log,
                                    env=self.env | {"SANDSTONE_DB": str(self.db)} | self.extra)
        self.until(lambda: '"name": "Sandstone"' in self.tree(), "the window")
        time.sleep(0.5 * self.longer)
        self.rest()

    def again(self, *args):
        """Starts a second copy, which hands over to the first and stops."""
        got = subprocess.run([self.exe, *self.args, *args], stdin=subprocess.DEVNULL, stdout=self.log, stderr=self.log, timeout=10,
                             env=self.env | {"SANDSTONE_DB": str(self.db)} | self.extra)
        assert got.returncode == 0, got.returncode

    def tree(self):
        s = next(self.run.glob("sway-ipc.*.sock"), None)
        if self.app and self.app.poll() is not None:
            raise AssertionError(f"the app stopped with {self.app.returncode}: {self.said()}")
        return subprocess.run(["swaymsg", "-s", str(s), "-t", "get_tree"], capture_output=True, text=True).stdout

    def close(self):
        """Closes the window the way a person does, so what is unsaved must be saved."""
        s = next(self.run.glob("sway-ipc.*.sock"))
        subprocess.run(["swaymsg", "-s", str(s), "kill"], capture_output=True)
        if not self.app:
            # Somebody else started it.
            return self.until(lambda: '"name": "Sandstone"' not in self.tree(), "the window to close")
        code = self.app.wait(8)
        assert code == 0, f"closed with code {code}: {self.said()}"

    def crash(self):
        self.app.send_signal(signal.SIGKILL)
        self.app.wait(8)

    def do(self, *lines):
        for line in lines:
            if line.startswith("wait "):
                line = f"wait {float(line[5:]) * self.longer:.2f}"
            assert self.app is None or self.app.poll() is None, f"the app stopped with {self.app.returncode}: {self.said()}"
            self.hands.stdin.write(line + "\n")
            self.hands.stdin.flush()
            got = self.hands.stdout.readline()
            assert got == "ok\n", got or self.said()
            if line.startswith("wait "):
                self.rest()

    def ask(self, sql, *a):
        """Reads the notes file, as somebody else would."""
        c = sqlite3.connect(f"file:{self.db}?mode=ro", uri=True, timeout=5)
        try:
            return c.execute(sql, a).fetchall()
        finally:
            c.close()

    def picture(self, name):
        p = self.pictures / f"{name}.png"
        subprocess.run(["grim", str(p)], env=self.env, check=True)
        return p

    def resize(self, x, y):
        s = next(self.run.glob("sway-ipc.*.sock"))
        subprocess.run(["swaymsg", "-s", str(s), f"output HEADLESS-1 resolution {x}x{y}"], check=True, capture_output=True)
        self.do(f"screen {x} {y}", "wait .6")

    def stop(self):
        for p in (self.app, self.hands, self.sway):
            if p and p.poll() is None:
                p.terminate()
                try:
                    p.wait(4)
                except subprocess.TimeoutExpired:
                    p.kill()
        self.log.close()
