"""A stand-in for the website: this version to install and a newer one to update to, both made from the build here."""
import hashlib, re, shutil, subprocess, threading
from functools import partial
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

APP = Path(__file__).resolve().parent.parent
LINE = APP.parent.parent / "sandstone-landing/public/install.sh"
SEED = Path("~/.config/sandstone-release/seed").expanduser()
NOW = re.search(r'^version = "(.*)"$', (APP / "Cargo.toml").read_text(), re.M)[1]
# As long as the real one, because it is written over it in the program.
NEXT = re.sub(r"\d", "9", NOW)


class Quiet(SimpleHTTPRequestHandler):
    def log_message(self, *_):
        pass


class Releases:
    def __init__(self, folder):
        self.at = Path(folder)
        self.server = ThreadingHTTPServer(("127.0.0.1", 0), partial(Quiet, directory=str(self.at)))
        self.place = f"http://127.0.0.1:{self.server.server_port}"
        threading.Thread(target=self.server.serve_forever, daemon=True).start()
        self.pack(NOW)

    def pack(self, version):
        """Puts the files of a version up, as bin/pack makes them."""
        root = self.at / "made" / version
        (root / "bin").mkdir(parents=True)
        (root / "licences.txt").write_text("The licence of every library.\n")
        subprocess.run([APP / "bin/share", root, root / "licences.txt"], check=True)
        exe = root / "bin/sandstone"
        subprocess.run(["strip", "--strip-unneeded", "-o", exe, APP / "target/debug/sandstone"], check=True)
        if version != NOW:
            exe.write_bytes(exe.read_bytes().replace(NOW.encode(), version.encode()))
        said = subprocess.run([exe, "--version"], capture_output=True, text=True).stdout
        assert said == f"sandstone {version} (stable)\n", said
        out = self.at / "releases" / version
        out.mkdir(parents=True)
        for name, how in (("Sandstone-linux-x86_64.tar.gz", "gzip -1"), ("Sandstone-linux-x86_64.tar.zst", "zstd -q -1")):
            subprocess.run(["tar", "-C", root, "-I", how, "-cf", out / name, "bin", "share"], check=True)
        gz = (out / "Sandstone-linux-x86_64.tar.gz").read_bytes()
        (self.at / "releases/latest.txt").write_text(
            f"linux x86_64 {version} /releases/{version}/Sandstone-linux-x86_64.tar.gz {len(gz)} {hashlib.sha256(gz).hexdigest()}\n")

    def announce(self, version, sequence=10**9):
        """Tells the app about a version, signed with the real key."""
        zst = self.at / "releases" / version / "Sandstone-linux-x86_64.tar.zst"
        subprocess.run([APP / "target/tools/bin/rune-update-sign", "manifest", "--app", "sandstone", "--artifact", "desktop", "--channel", "stable",
                        "--version", version, "--sequence", str(sequence), "--target", f"linux-x64-zst={zst}@{version}/{zst.name}",
                        "--key-file", SEED, "--out", self.at / "releases/latest.json"], check=True, capture_output=True)

    def install(self, env):
        r = subprocess.run(["sh", LINE], env=env | {"SANDSTONE_PLACE": self.place}, capture_output=True, text=True)
        assert r.returncode == 0, r.stdout + r.stderr
        return r.stdout
