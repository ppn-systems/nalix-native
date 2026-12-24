#!/usr/bin/env python3
"""Builds the native library for one target and packs what C programs need into a folder and a zip file.

Usage: scripts/package-native.py <Rust target> <name of the platform> <output directory>
"""

import json
import shutil
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
CRATE = ROOT / "clients/native"


def cargo(*arguments, crate=CRATE, **options):
    return subprocess.run(["cargo", *arguments], cwd=crate, check=True, **options)


def libraries(target):
    """The files Cargo builds, and where each goes."""
    if "windows" in target:
        return {"nalix.dll": "bin", "nalix.dll.lib": "lib", "nalix.lib": "lib"}
    return {"libnalix.dylib" if "apple" in target else "libnalix.so": "lib", "libnalix.a": "lib"}


def linked_packages(metadata):
    """The crates that become a part of the library: not those that only build or test it."""
    nodes = {node["id"]: node for node in metadata["resolve"]["nodes"]}
    found, waiting = set(), [metadata["resolve"]["root"]]
    while waiting:
        for dependency in nodes[waiting.pop()]["deps"]:
            is_linked = any(kind["kind"] is None for kind in dependency["dep_kinds"])
            if is_linked and dependency["pkg"] not in found:
                found.add(dependency["pkg"])
                waiting.append(dependency["pkg"])
    # Those without a source are in this repository.
    return sorted((p for p in metadata["packages"] if p["id"] in found and p["source"]), key=lambda p: (p["name"], p["version"]))


def license_files(package):
    folder = Path(package["manifest_path"]).parent
    names = ("LICEN", "COPY", "NOTICE", "UNLICEN")
    files = [f for f in sorted(folder.iterdir()) if f.is_file() and f.name.upper().startswith(names)]
    if not files:
        raise SystemExit(f"{package['name']} has no license file")
    # Where there is a choice, take the short one.
    if " AND " not in package["license"]:
        return [f for f in files if f.name.upper().startswith("LICENSE-MIT")] or files
    return files


def third_party_licenses(target, crate=CRATE):
    command = ("metadata", "--format-version", "1", "--locked", "--filter-platform", target)
    output = cargo(*command, crate=crate, stdout=subprocess.PIPE)
    packages_of = {}
    for package in linked_packages(json.loads(output.stdout)):
        for file in license_files(package):
            text = file.read_text(encoding="utf-8", errors="replace").replace("\r\n", "\n").strip()
            packages_of.setdefault(text, []).append(f"{package['name']} {package['version']}")
    line = "=" * 80
    parts = [f"{line}\n{', '.join(packages)}\n{line}\n\n{text}\n" for text, packages in packages_of.items()]
    return "\n".join(["The library contains the following packages.\n", *parts])


def main():
    if len(sys.argv) != 4:
        raise SystemExit(__doc__)
    target, platform = sys.argv[1:3]
    folder = Path(sys.argv[3]).resolve() / f"libnalix-{platform}"
    if folder.exists():
        raise SystemExit(f"{folder} exists already")

    cargo("build", "--release", "--locked", "--target", target)
    metadata = cargo("metadata", "--format-version", "1", "--no-deps", stdout=subprocess.PIPE)
    built = Path(json.loads(metadata.stdout)["target_directory"]) / target / "release"
    for name, place in libraries(target).items():
        (folder / place).mkdir(parents=True, exist_ok=True)
        shutil.copy(built / name, folder / place)
        if name.endswith(".a"):
            subprocess.run(["strip", "-S", folder / place / name], check=True)

    (folder / "include").mkdir()
    shutil.copy(CRATE / "include/nalix.h", folder / "include")
    shutil.copy(CRATE / "CHANGELOG.md", folder)
    shutil.copy(ROOT / "LICENSE", folder)
    (folder / "THIRD-PARTY-LICENSES.txt").write_text(third_party_licenses(target), encoding="utf-8")
    print(shutil.make_archive(str(folder), "zip", folder.parent, folder.name))


if __name__ == "__main__":
    main()
