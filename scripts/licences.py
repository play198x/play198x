#!/usr/bin/env python3
"""Write the Help page of licences for everything built into an app.

Usage: licences.py <page.html or page.txt> <Cargo.toml> <target>

Lists the crates that the package links, from its own lock file, with each one's
licence text. It fails if a crate has no text to show, or a licence nobody has
checked against the app's own GPL.
"""
import html
import json
import pathlib
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
OURS = "GPL-2.0-or-later"
# Which licence we take a crate under, and the files that hold its text.
CHECKED = {
    "MIT": ("MIT", ["LICENSE-MIT", "LICENSE", "LICENCE", "LICENSE.md", "LICENSE.txt"]),
    "MIT OR Apache-2.0": ("MIT", ["LICENSE-MIT", "license-mit"]),
    "Apache-2.0/MIT": ("MIT", ["LICENSE-MIT"]),
    "Apache-2.0 OR MIT": ("MIT", ["LICENSE-MIT"]),
    "Unlicense OR MIT": ("MIT", ["LICENSE-MIT"]),
    "CC0-1.0 OR MIT-0 OR Apache-2.0": ("MIT-0", ["LICENSE-MIT0"]),
    "(MIT OR Apache-2.0) AND Unicode-3.0": ("MIT and Unicode-3.0", ["LICENSE-MIT", "LICENSE-UNICODE"]),
    "Zlib": ("Zlib", ["LICENSE"]),
}


def run(*command):
    return subprocess.run(command, check=True, capture_output=True, text=True, cwd=ROOT).stdout


def linked(manifest, target):
    """The crates in the package, without those only its tests or builds use."""
    data = json.loads(run("cargo", "metadata", "--locked", "--format-version", "1",
                          "--filter-platform", target,
                          "--manifest-path", manifest))
    packages = {package["id"]: package for package in data["packages"]}
    needs = {node["id"]: [dep["pkg"] for dep in node["deps"]
                          if any(kind["kind"] is None for kind in dep["dep_kinds"])]
             for node in data["resolve"]["nodes"]}
    found, waiting = set(), [data["resolve"]["root"]]
    while waiting:
        package = waiting.pop()
        if package not in found:
            found.add(package)
            waiting += needs[package]
    return sorted((packages[package] for package in found), key=lambda p: (p["name"], p["version"]))


def text_of(folder, names):
    for name in names:
        if (folder / name).is_file():
            return (folder / name).read_text(encoding="utf-8").strip()
    sys.exit(f"no licence text in {folder}")


def main():
    page, manifest, target = sys.argv[1:]
    ours, others = [], []
    for package in linked(pathlib.Path(manifest).resolve(), target):
        name = f'{package["name"]} {package["version"]}'
        if package["license"] == OURS:
            ours.append(name)
            continue
        if package["license"] not in CHECKED:
            sys.exit(f'{name}: check the licence "{package["license"]}" against {OURS}, then add it here')
        taken, files = CHECKED[package["license"]]
        folder = pathlib.Path(package["manifest_path"]).parent
        both = files if " and " in taken else [files]
        texts = [text_of(folder, [part] if isinstance(part, str) else part) for part in both]
        others.append((name, taken, "\n\n".join(texts)))
    sysroot = pathlib.Path(run("rustc", "--print", "sysroot").strip())
    # Rust ships its licence as a template, and names its authors only as contributors.
    rust = text_of(sysroot / "share/doc/rust/licenses", ["MIT.txt"])
    rust = rust.replace("<year> <copyright holders>", "The Rust Project contributors")
    others.append(("The Rust standard library", "MIT", rust))

    licence = (ROOT / "LICENSE").read_text(encoding="utf-8").strip()
    write = as_text if page.endswith(".txt") else as_html
    pathlib.Path(page).write_text(write(ours, others, licence), encoding="utf-8")


def as_text(ours, others, licence):
    parts = ["""Play198x is free software. You can share it and change it under the GNU General Public License, version 2 or any later version. It comes with no warranty. The source is at github.com/play198x/play198x.

The files you open with Play198x keep their own copyright.

LIBRARIES BY OTHER PEOPLE"""]
    parts += [f"{name}\n{taken}\n\n{text}" for name, taken, text in others]
    parts.append("PARTS FROM THE 198X FAMILY\n\nThese share Play198x's licence:\n" + "\n".join(ours))
    parts.append(f"GNU GENERAL PUBLIC LICENSE, VERSION 2\n\n{licence}")
    return "\n\n\n".join(parts) + "\n"


def as_html(ours, others, licence):
    page = ["""<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<title>Licences</title>
<meta name="description" content="The licences of Play198x and the libraries inside it.">
<link rel="stylesheet" href="help.css">
</head>
<body>
<p><a href="index.html">Play198x Help</a></p>
<h1>Licences</h1>
<p>Play198x is free software. You can share it and change it under the GNU General Public License, version 2 or any later version. It comes with no warranty. The source is at <a href="https://github.com/play198x/play198x">github.com/play198x/play198x</a>.</p>
<p>The files you open with Play198x keep their own copyright.</p>
<h2>Libraries by other people</h2>"""]
    for name, taken, text in others:
        page.append(f"<h3>{html.escape(name)}</h3>\n<p>{html.escape(taken)}</p>\n<pre>{html.escape(text)}</pre>")
    page.append("<h2>Parts from the 198x family</h2>\n<p>These share Play198x's licence:</p>\n<ul>")
    page += [f"<li>{html.escape(name)}</li>" for name in ours]
    page.append(f"</ul>\n<h2>GNU General Public License, version 2</h2>\n<pre>{html.escape(licence)}</pre>\n</body>\n</html>\n")
    return "\n".join(page)


main()
