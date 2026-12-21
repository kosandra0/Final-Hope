"""Writes THIRD_PARTY_LICENSES.md from the packages that end up in the Windows and Android apps.

Run from the project folder after `npm ci`, whenever dependencies change:  python tools/licenses.py
"""

import json
import pathlib
import subprocess

TARGETS = ["x86_64-pc-windows-msvc", "armv7-linux-androideabi", "aarch64-linux-android"]
APP = "finalhope-desktop"
NPM = ["@tauri-apps/api", "react", "react-dom", "scheduler"]
ALSO = """The Android app also contains AndroidX and Material Components libraries and the Kotlin standard library (Apache-2.0).
The app and the website use the fonts Martian Mono and Schibsted Grotesk; the app's themes also use Nunito (Copyright 2014 The Nunito Project Authors), Rubik Glitch (Copyright 2020 The Rubik Filtered Project Authors), Space Grotesk (Copyright 2020 The Space Grotesk Project Authors), Saira Stencil One (Copyright 2019 The Saira Stencil Project Authors) and Oxanium (Copyright 2019 The Oxanium Project Authors). All are under the SIL Open Font License 1.1.
SQLite is in the public domain."""


def texts(folder):
    names = ("license", "licence", "copying", "notice", "unlicense", "copyright")
    found = [f for f in sorted(folder.iterdir()) if f.is_file() and f.name.lower().startswith(names)]
    found += [f for f in sorted(folder.glob("LICENSES/*")) if f.is_file()]
    return [f.read_text(encoding="utf8", errors="replace").strip().replace("\r\n", "\n") for f in found]


packages = {}
for target in TARGETS:
    command = ["cargo", "metadata", "--format-version", "1", "--locked", "--filter-platform", target]
    data = json.loads(subprocess.run(command, capture_output=True, check=True).stdout)
    by_id = {package["id"]: package for package in data["packages"]}
    nodes = {node["id"]: node for node in data["resolve"]["nodes"]}
    todo, seen = [next(i for i, p in by_id.items() if p["name"] == APP)], set()
    while todo:
        one = todo.pop()
        if one in seen:
            continue
        seen.add(one)
        # Tools that only run during the build are not part of the app.
        todo += [d["pkg"] for d in nodes[one]["deps"] if any(k["kind"] is None for k in d["dep_kinds"])]
    for one in seen:
        package = by_id[one]
        if package["source"]:
            folder = pathlib.Path(package["manifest_path"]).parent
            packages[f"{package['name']} {package['version']}"] = (
                package["name"], package["version"], package["license"] or "see its text",
                package["repository"] or "", folder)

for name in NPM:
    folder = pathlib.Path("apps/desktop/node_modules") / name
    if folder.is_dir():
        data = json.loads((folder / "package.json").read_text(encoding="utf8"))
        packages[f"{name} (npm) {data['version']}"] = (f"{name} (npm)", data["version"], data["license"], "", folder)

rows, without, by_text = [], [], {}
for label, (name, version, licence, source, folder) in sorted(packages.items()):
    rows.append(f"| {name} | {version} | {licence} |")
    found = texts(folder)
    if not found:
        without.append(f"- {label}: {licence}. {source}")
    for text in found:
        # Copies often differ only in their line breaks and spaces.
        by_text.setdefault(" ".join(text.split()), (text, []))[1].append(label)

out = ["# Third-party software", "", "FINAL-HOPE contains the software below. Each part stays under its own licence.",
       "", "| Name | Version | Licence |", "|---|---|---|", *rows, "", ALSO, "",
       "## No licence file in the package", "", *without, "", "## Licence texts", ""]
for text, labels in by_text.values():
    out += [f"### {', '.join(dict.fromkeys(labels))}", "", "~~~text", text.replace("~~~", "~ ~ ~"), "~~~", ""]
pathlib.Path("THIRD_PARTY_LICENSES.md").write_text("\n".join(out), encoding="utf8", newline="\n")
print(len(rows), "packages,", len(by_text), "texts,", len(without), "without a file")
for licence in sorted({p[2] for p in packages.values()}):
    print(" ", licence)
