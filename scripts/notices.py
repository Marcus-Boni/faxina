"""Writes THIRD_PARTY_NOTICES.txt from the license files of everything linked into faxina.exe.

python scripts/notices.py          rewrite the file
python scripts/notices.py --check  fail if it is out of date (CI)
"""
import json
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "THIRD_PARTY_NOTICES.txt"
TARGET = "x86_64-pc-windows-msvc"


def licenses(folder, deep):
    walk = folder.rglob("*") if deep else folder.glob("*")
    words = ("license", "copying", "notice", "copyright")
    code = (".rs", ".py", ".json", ".toml", ".js", ".ts")
    return sorted(p for p in walk
                  if p.is_file() and p.suffix not in code and any(w in p.name.lower() for w in words))


meta = json.loads(subprocess.run(
    ["cargo", "metadata", "--format-version=1", "--locked", "--filter-platform", TARGET],
    cwd=ROOT, check=True, capture_output=True).stdout)
packages = {p["id"]: p for p in meta["packages"]}
nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
ours = set(meta["workspace_members"])

todo, seen = [i for i in ours if packages[i]["name"] == "faxina"], set()
while todo:
    at = todo.pop()
    if at in seen:
        continue
    seen.add(at)
    todo += [d["pkg"] for d in nodes[at]["deps"] if any(k["kind"] is None for k in d["dep_kinds"])]

texts = {}  # license text -> who uses it
for i in sorted(seen - ours, key=lambda i: (packages[i]["name"], packages[i]["version"])):
    p = packages[i]
    folder = Path(p["manifest_path"]).parent
    # A git package lives in a workspace that keeps the shared license at its root.
    from_git = (p["source"] or "").startswith("git+")
    found = licenses(folder, deep=from_git)
    if from_git:
        top = next(d for d in folder.parents if (d / ".git").exists() or (d / "Cargo.lock").exists())
        found += licenses(top, deep=False)
    if not found:
        sys.exit(f"no license file: {p['name']} {p['version']} ({p['license']})")
    for f in found:
        text = "\n".join(x.rstrip() for x in f.read_text("utf-8").splitlines()).strip()
        texts.setdefault(text, []).append(f"{p['name']} {p['version']} ({p['license']})")

# What cargo metadata cannot see: the standard library, and code or data that packages copied from
# elsewhere and credit only in their source comments. Review it when the Rust or Rune version changes.
extra = (ROOT / "scripts" / "notices-extra.txt").read_text("utf-8").strip()

line = "=" * 78
parts = ["faxina.exe includes the third-party software below. Above each license text is the\n"
         "list of packages it applies to. Faxina itself is under the MIT license, in LICENSE."]
for text, users in texts.items():
    parts.append(f"{line}\n" + "\n".join(dict.fromkeys(users)) + f"\n{line}\n\n{text}")
parts.append(f"{line}\nRust standard library and embedded code and data\n{line}\n\n{extra}")
new = "\n\n".join(parts) + "\n"

if "--check" in sys.argv:
    if not OUT.exists() or OUT.read_text("utf-8") != new:
        sys.exit("THIRD_PARTY_NOTICES.txt is out of date: run python scripts/notices.py")
else:
    OUT.write_text(new, "utf-8", newline="\n")
    print(f"{len(seen - ours)} packages, {len(texts)} texts")
