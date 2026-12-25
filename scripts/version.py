#!/usr/bin/env python3
"""The version of a release. Everything in this repository is released together, under one version.

Usage:
  scripts/version.py          Print the version. Fails when the projects do not agree on one.
  scripts/version.py 1.2.3    Write a new version into every project. Before it can come 1.2.3-alpha.1, -beta.1 and -rc.1.
"""

import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
# Python has no other names for what comes before a release, so no wheels could be built.
NUMBER = r"\d+\.\d+\.\d+(?:-(?:alpha|beta|rc)\.(?:0|[1-9]\d*))?"

# File, and what stands around the version in it.
PLACES = [
    ("clients/native/Cargo.toml", r'\nversion = "', '"'),
    ("clients/native/Cargo.lock", r'name = "nalix-native"\nversion = "', '"'),
    ("clients/python/Cargo.toml", r'\nversion = "', '"'),
    ("clients/python/Cargo.lock", r'name = "nalix-native"\nversion = "', '"'),
    ("clients/python/Cargo.lock", r'name = "nalix-python"\nversion = "', '"'),
    ("examples/rust/Cargo.lock", r'name = "nalix-native"\nversion = "', '"'),
    ("clients/ts/package.json", r'"version": "', '"'),
    ("clients/ts/package-lock.json", r'^\{\n  "name": "@ppnsys/nalix-sdk",\n  "version": "', '"'),
    ("clients/ts/package-lock.json", r'"": \{\n      "name": "@ppnsys/nalix-sdk",\n      "version": "', '"'),
    ("clients/ts/src/abstractions/version.ts", r"SDK_VERSION = '", "'"),
    ("nxproto/src/NxProto/NxProto.csproj", "<Version>", "</Version>"),
]


def find(file, before, after):
    text = (ROOT / file).read_bytes().decode("utf-8")
    match = re.search(f"({before})({NUMBER})(?={after})", text)
    if match is None:
        raise SystemExit(f"{file}: no version found")
    return text, match


def main():
    if len(sys.argv) > 2 or (len(sys.argv) == 2 and not re.fullmatch(NUMBER, sys.argv[1])):
        raise SystemExit(__doc__)
    if len(sys.argv) == 2:
        for place in PLACES:
            text, match = find(*place)
            text = text[: match.start(2)] + sys.argv[1] + text[match.end(2) :]
            (ROOT / place[0]).write_bytes(text.encode("utf-8"))

    versions = {place[0]: find(*place)[1].group(2) for place in PLACES}
    if len(set(versions.values())) != 1:
        lines = "\n".join(f"  {version}  {file}" for file, version in versions.items())
        raise SystemExit(f"The projects have different versions. Set one with scripts/version.py <version>.\n{lines}")
    print(next(iter(versions.values())))


if __name__ == "__main__":
    main()
