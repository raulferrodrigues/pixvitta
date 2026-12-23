#!/usr/bin/env python3
"""Writes the licences of everything in the native app to one file, which its
packages have to include.

usage: licenses.py <output> [target] [--qt <directory>] [--also <name> <file>]

`target` is the Rust target the package is for, the machine's own if left out.
`--qt` is the Qt release a package brings, such as qt/6.12.1/gcc_64. `--also` is
anything else it brings, with the file its licence is in.
Needs cargo on PATH, with the core's crates downloaded.

licenses/ has the standard texts, by their SPDX names, for parts that only name
their licence.
"""
import argparse
import glob
import json
import os
import re
import subprocess
import sys
import tarfile

CORE = os.path.join(os.path.dirname(os.path.abspath(__file__)), "core")
VENDOR = os.path.join(CORE, "vendor")
STANDARD = os.path.join(CORE, "..", "licenses")
LICENCE_FILE = re.compile(r"(licen[cs]e|copying|copyright|notice|unlicense)([.-].*)?$", re.I)

# Parts of a Qt release that a package has no use for.
QT_LEFT_OUT = ("Bootstrap", "QSQLite", "Test", "WaylandCompositor")

HEADER = """\
Pixvitta
https://github.com/raulferrodrigues/pixvitta

Pixvitta is free software under the GNU General Public License, version 3. Its
source is at the address above, with that of the C libraries built into it. The
source of the Rust crates is at https://crates.io.

Portions of this software are copyright (c) The FreeType Project
(www.freetype.org). All rights reserved.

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
        about = [package["license"], package["repository"]]
        if not any(texts):
            texts = standard(package["license"], package["name"])
            about += package["authors"]
        about = "\n".join(filter(None, about))
        yield f'{package["name"]} {package["version"]}', about, texts


def qt(directory):
    """Qt, and each library inside it, from the notices its release comes with."""
    notices = sorted(glob.glob(os.path.join(directory, "sbom", "*.spdx.json")))
    if not notices:
        sys.exit(f"No notices in {directory}/sbom")
    version = os.path.basename(notices[0]).split("-")[1].removesuffix(".spdx.json")
    yield f"Qt {version}", (
        "GNU Lesser General Public License, version 3\n"
        "Copyright (C) The Qt Company Ltd. and other contributors.\n"
        "https://download.qt.io/official_releases/qt/"
    ), []

    parts = {}
    for path in notices:
        with open(path, encoding="utf-8") as file:
            document = json.load(file)
        own = {licence["licenseId"]: licence["extractedText"] for licence in document["hasExtractedLicensingInfos"]}
        for package in document["packages"]:
            module, attribution, name = package["name"].partition("_Attribution_")
            if module.startswith(QT_LEFT_OUT) or not (attribution or module.startswith("Bundled")):
                continue
            name = f'{name or module.removeprefix("Bundled")} {package["versionInfo"]}'.removesuffix(" unknown")
            licence = package["licenseConcluded"]
            about = "\n".join(["In Qt", licence, package["copyrightText"]])
            parts[name] = about, standard(licence, name, own)
    for name in sorted(parts, key=str.lower):
        yield name, *parts[name]

    for path in glob.glob(os.path.join(directory, "lib", "libicudata.so.*.*")):
        yield f'ICU {path.split(".so.")[1]}', "https://github.com/unicode-org/icu", standard("ICU", "ICU")


def standard(expression, name, own={}):
    """The texts of an SPDX expression, with the first of each choice."""
    texts = []
    for choice in expression.strip("()").split(" AND "):
        licence = re.split(r" OR |/", choice)[0].strip("() ")
        text = own.get(licence) or read(os.path.join(STANDARD, f"{licence}.txt"))
        if not text:
            sys.exit(f"{name} needs the text of {licence} in native/licenses")
        texts.append(text)
    return texts


def read(path):
    if not os.path.isfile(path):
        return ""
    with open(path, "rb") as file:
        return decode(file.read())


def decode(data):
    return data.decode("utf-8", "replace").replace("\r\n", "\n").replace("\f", "").strip("\n")


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("output")
    parser.add_argument("target", nargs="?")
    parser.add_argument("--qt")
    parser.add_argument("--also", nargs=2, action="append", default=[])
    options = parser.parse_args()
    target = options.target or re.search(
        r"^host: (.*)$", subprocess.check_output(["rustc", "-vV"], text=True), re.M
    ).group(1)

    # Many share a text, which is written once.
    names, order = {}, []
    also = [(name, "", [read(file) or sys.exit(f"No licence in {file}")]) for name, file in options.also]
    parts = [*vendored(), *also, *(qt(options.qt) if options.qt else []), *crates(target)]
    for name, _, texts in parts:
        for text in filter(None, texts):
            if text not in names:
                names[text] = []
                order.append(text)
            names[text].append(name)

    rule = "-" * 78
    with open(options.output, "w", encoding="utf-8") as file:
        file.write(HEADER)
        file.write(f"\n{rule}\nGNU General Public License, version 3\n{rule}\n\n")
        file.write(read(os.path.join(CORE, "..", "..", "LICENSE")) + "\n")
        file.write(f"\n{rule}\nThe parts\n{rule}\n\n")
        for name, about, _ in parts:
            file.write(name + "".join(f"\n    {line}" for line in about.split("\n") if line) + "\n")
        for text in order:
            file.write(f"\n{rule}\n" + "\n".join(names[text]) + f"\n{rule}\n\n{text}\n")


main()
