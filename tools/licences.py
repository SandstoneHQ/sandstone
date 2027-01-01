"""Writes the name and licence of every library and font inside the app to one file, and stops at a licence that isn't allowed.

    tools/licences.py OUT
"""
import json
import pathlib
import re
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
# Each of these lets anybody use, change and sell the result.
ALLOWED = {"MIT", "MIT-0", "Apache-2.0", "Apache-2.0 WITH LLVM-exception", "BSD-2-Clause", "BSD-3-Clause", "ISC", "Zlib", "0BSD", "BSL-1.0", "CC0-1.0", "Unlicense", "Unicode-3.0", "OFL-1.1", "CDLA-Permissive-2.0"}
# These only ask that people can get the source of the library itself, so the file says where it is. We don't change any.
SOURCE = {"MPL-2.0", "MPL-2.0+"}


def allowed(licence):
    return any(all(p.strip(" ()") in ALLOWED | SOURCE for p in choice.split(" AND ")) for choice in re.split(r" OR |/", licence))


def main(out):
    meta = json.loads(subprocess.run(["cargo", "metadata", "--format-version", "1", "--locked"], cwd=ROOT, check=True, capture_output=True, encoding="utf-8").stdout)
    parts, texts, bad = [], {}, []
    for p in sorted(meta["packages"], key=lambda p: p["name"]):
        if p["id"] in meta["workspace_members"]:
            continue
        licence = p["license"] or ""
        if not allowed(licence):
            bad.append(f"{p['name']} {licence or 'says no licence'}")
        folder = pathlib.Path(p["manifest_path"]).parent
        # Parts of a bigger project keep the text at its top.
        for place in [folder, *folder.parents][:3]:
            found = [f for f in sorted(place.glob("*")) if f.is_file() and re.match(r"(?i)(licen[cs]e|copying|unlicense|notice)", f.name)]
            if found:
                break
        body = "\n\n".join(f.read_text(encoding="utf-8", errors="replace").strip() for f in found)
        where = f", its source is at https://crates.io/crates/{p['name']}/{p['version']}" if licence in SOURCE else ""
        texts.setdefault(body, []).append(f"{p['name']} {p['version']} ({licence}){where}")
    if bad:
        sys.exit("Not allowed: " + ", ".join(bad))
    for f in sorted((ROOT / "assets/fonts").glob("OFL*.txt")):
        texts.setdefault(f.read_text(encoding="utf-8", errors="replace").strip(), []).append({"OFL": "Figtree"}.get(f.stem, f.stem.removeprefix("OFL-")) + " (OFL-1.1)")
    for f in sorted((ROOT / "assets/icon-licences").glob("*.txt")):
        texts.setdefault(f.read_text(encoding="utf-8", errors="replace").strip(), []).append(f.stem)
    texts.setdefault("", [])
    for body, names in texts.items():
        if names:
            parts.append("\n".join(names) + "\n\n" + (body or "The licence is the one named above."))
    pathlib.Path(out).write_text(("\n\n" + "-" * 80 + "\n\n").join(["Sandstone is made with the work of many people. These are their licences. Icons are from Lucide (ISC), and shapes for the Canvas also from Tabler Icons (MIT), Simple Icons (CC0), Devicon (MIT) and Codicons (CC BY 4.0, by Microsoft, made into one colour). Logos belong to their owners.", *parts]) + "\n", encoding="utf-8")


main(sys.argv[1])
