#!/usr/bin/env python3
"""Writes the licences of everything in the native app to one file, which its
packages have to include.

usage: licenses.py <output> [target]

`target` is the Rust target the package is for, the machine's own if left out.
Needs cargo on PATH, with the core's crates downloaded.
"""
import json
import os
import re
import subprocess
import sys
import tarfile

CORE = os.path.join(os.path.dirname(os.path.abspath(__file__)), "core")
VENDOR = os.path.join(CORE, "vendor")
LICENCE_FILE = re.compile(r"(licen[cs]e|copying|copyright|notice|unlicense)([.-].*)?$", re.I)

HEADER = """\
Pixvitta
https://github.com/raulferrodrigues/pixvitta

Pixvitta is free software under the GNU General Public License, version 3. Its
source, and that of the libraries it includes, is at the address above.

Portions of this software are copyright (c) The FreeType Project
(www.freetype.org). All rights reserved.

The Linux app includes Qt (https://www.qt.io), copyright (c) The Qt Company
Ltd. and others, under the GNU Lesser General Public License, version 3.

The parts it is made of, and the licences they are under, follow.
"""


def vendored():
    """Each bundled C library, with the texts of its licence."""
    for entry in sorted(os.listdir(VENDOR)):
        path = os.path.join(VENDOR, entry)
        if os.path.isdir(path):
            texts = [read(os.path.join(path, name)) for name in sorted(os.listdir(path)) if LICENCE_FILE.match(name)]
            yield entry, "", texts
        elif ".tar." in entry:
            name = entry[: entry.index(".tar.")]
            with tarfile.open(path) as tar:
                yield name, "", list(licences_in(tar, name))


def licences_in(tar, name):
    found = False
    header = None
    for member in tar:
        inside = member.name[len(name) + 1 :]
        if member.isfile() and (LICENCE_FILE.match(inside) or inside == "docs/FTL.TXT"):
            found = True
            yield decode(tar.extractfile(member).read())
        elif inside == "include/ffnvcodec/dynlink_loader.h":
            header = decode(tar.extractfile(member).read())
    # NVIDIA's headers carry theirs in each file.
    if not found and header:
        found = True
        yield header[: header.index("*/")].replace("/*", "").replace("\n * ", "\n").replace("\n *", "\n")
    if not found:
        sys.exit(f"No licence in {name}")


def crates(target):
    """Each Rust crate that ends up in the app, with the texts of its licence."""
    metadata = json.loads(
        subprocess.check_output(
            ["cargo", "metadata", "--format-version", "1", "--filter-platform", target], cwd=CORE
        )
    )
    packages = {package["id"]: package for package in metadata["packages"]}
    nodes = {node["id"]: node for node in metadata["resolve"]["nodes"]}
    root = metadata["resolve"]["root"]
    used, left = set(), [root]
    while left:
        current = left.pop()
        if current in used:
            continue
        used.add(current)
        left += [
            dependency["pkg"]
            for dependency in nodes[current]["deps"]
            if any(kind["kind"] is None for kind in dependency["dep_kinds"])
        ]
    for package in sorted((packages[id] for id in used - {root}), key=lambda package: package["name"]):
        folder = os.path.dirname(package["manifest_path"])
        texts = [read(os.path.join(folder, name)) for name in sorted(os.listdir(folder)) if LICENCE_FILE.match(name)]
        about = "\n".join(filter(None, [package["license"], package["repository"]]))
        yield f'{package["name"]} {package["version"]}', about, texts


def read(path):
    if not os.path.isfile(path):
        return ""
    with open(path, "rb") as file:
        return decode(file.read())


def decode(data):
    return data.decode("utf-8", "replace").replace("\r\n", "\n").replace("\f", "").strip("\n")


def main():
    output = sys.argv[1]
    target = sys.argv[2] if len(sys.argv) > 2 else re.search(
        r"^host: (.*)$", subprocess.check_output(["rustc", "-vV"], text=True), re.M
    ).group(1)

    # Many share a text, which is written once.
    names, order = {}, []
    parts = [*vendored(), *crates(target)]
    for name, _, texts in parts:
        for text in filter(None, texts):
            if text not in names:
                names[text] = []
                order.append(text)
            names[text].append(name)

    rule = "-" * 78
    with open(output, "w", encoding="utf-8") as file:
        file.write(HEADER)
        file.write(f"\n{rule}\nGNU General Public License, version 3\n{rule}\n\n")
        file.write(read(os.path.join(CORE, "..", "..", "LICENSE")) + "\n")
        file.write(f"\n{rule}\nThe parts\n{rule}\n\n")
        for name, about, _ in parts:
            file.write(name + "".join(f"\n    {line}" for line in about.split("\n") if line) + "\n")
        for text in order:
            file.write(f"\n{rule}\n" + "\n".join(names[text]) + f"\n{rule}\n\n{text}\n")


main()
