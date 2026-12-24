#!/usr/bin/env python3
"""Decides which packages release.yml has to build, and removes those from the draft that are out of date.

A package stays in the draft when none of its sources changed since the commit the draft was made from. So what is
missing, for example because a runner is still busy, is built by the next commit, and everything else is left alone.

Usage:
  release_plan.py drafts                      Print the commit of every draft as JSON, before the notes are written.
  release_plan.py packages [ID DRAFTS]        Write the packages to build. With the ID of the draft and what the first
                                              command printed, only those the draft does not have.

Environment: GH_TOKEN and GITHUB_REPOSITORY for all but `packages` alone, GITHUB_SHA, GITHUB_OUTPUT.
"""

import json
import os
import subprocess
import sys

SOURCES = {
    "libnalix": ["clients/native", "scripts/package-native.py", "LICENSE"],
    "python": ["clients/native", "clients/python", "scripts/package-native.py", "scripts/package-python.py", "LICENSE"],
    "nxproto": ["nxproto/src", "Directory.Build.props"],
}
WORKFLOW = [".github/workflows/package.yml"]

# The image has glibc 2.28, so the library also runs on older distributions.
MANYLINUX = "quay.io/pypa/manylinux_2_28_"

# Both kinds of macOS share a runner, because those are scarce. Every platform is `name=target of the compiler`.
PACKAGES = [
    {"product": "libnalix", "name": "linux-x64", "os": "ubuntu-latest", "container": MANYLINUX + "x86_64",
     "targets": "linux-x64=x86_64-unknown-linux-gnu"},
    {"product": "libnalix", "name": "linux-arm64", "os": "ubuntu-24.04-arm", "container": MANYLINUX + "aarch64",
     "targets": "linux-arm64=aarch64-unknown-linux-gnu"},
    {"product": "libnalix", "name": "win-x64", "os": "windows-latest", "container": "",
     "targets": "win-x64=x86_64-pc-windows-msvc"},
    {"product": "libnalix", "name": "osx", "os": "macos-latest", "container": "",
     "targets": "osx-arm64=aarch64-apple-darwin osx-x64=x86_64-apple-darwin"},
    {"product": "python", "name": "linux-x64", "os": "ubuntu-latest", "container": MANYLINUX + "x86_64",
     "targets": "manylinux_2_28_x86_64=x86_64-unknown-linux-gnu"},
    {"product": "python", "name": "linux-arm64", "os": "ubuntu-24.04-arm", "container": MANYLINUX + "aarch64",
     "targets": "manylinux_2_28_aarch64=aarch64-unknown-linux-gnu"},
    {"product": "python", "name": "win-x64", "os": "windows-latest", "container": "",
     "targets": "win_amd64=x86_64-pc-windows-msvc"},
    {"product": "python", "name": "osx", "os": "macos-latest", "container": "",
     "targets": "macosx_11_0_arm64=aarch64-apple-darwin macosx_11_0_x86_64=x86_64-apple-darwin"},
    {"product": "nxproto", "name": "linux-x64", "os": "ubuntu-latest", "container": "", "targets": "linux-x64=linux-x64"},
    {"product": "nxproto", "name": "linux-arm64", "os": "ubuntu-24.04-arm", "container": "",
     "targets": "linux-arm64=linux-arm64"},
    {"product": "nxproto", "name": "win-x64", "os": "windows-latest", "container": "", "targets": "win-x64=win-x64"},
    {"product": "nxproto", "name": "osx", "os": "macos-latest", "container": "",
     "targets": "osx-arm64=osx-arm64 osx-x64=osx-x64"},
]


def api(*arguments):
    return subprocess.run(["gh", "api", *arguments], check=True, stdout=subprocess.PIPE).stdout


def releases(path):
    return f"repos/{os.environ['GITHUB_REPOSITORY']}/releases{path}"


def python_version():
    """The version as Python writes it: 1.0.0-rc.1 becomes 1.0.0rc1."""
    version = subprocess.run([sys.executable, "scripts/version.py"], check=True, capture_output=True, text=True).stdout
    number, _, suffix = version.strip().partition("-")
    return number + suffix.replace(".", "").replace("alpha", "a").replace("beta", "b")


def files_of(package):
    platforms = [pair.split("=")[0] for pair in package["targets"].split()]
    if package["product"] == "python":
        return {f"nalix-{python_version()}-cp310-abi3-{platform}.whl" for platform in platforms}
    return {f"{package['product']}-{platform}.zip" for platform in platforms}


def is_unchanged(product, commit):
    """False as well when the commit is unknown."""
    command = ["git", "diff", "--quiet", commit, os.environ["GITHUB_SHA"], "--", *SOURCES[product], *WORKFLOW]
    return bool(commit) and subprocess.run(command, stderr=subprocess.DEVNULL).returncode == 0


def missing(assets, commit):
    """The packages that a draft made from this commit does not have, after removing what is out of date from it."""
    current = {product for product in SOURCES if is_unchanged(product, commit)}
    keep = {name for p in PACKAGES if p["product"] in current for name in files_of(p)}
    present = {asset["name"] for asset in assets if asset["state"] == "uploaded"} & keep
    for asset in assets:
        if asset["name"] not in present:
            print(f"Removes {asset['name']}")
            api("-X", "DELETE", releases(f"/assets/{asset['id']}"))
    return [package for package in PACKAGES if not files_of(package) <= present]


def main():
    if sys.argv[1:] == ["drafts"]:
        found = json.loads(api(releases("?per_page=100")))
        print(json.dumps({release["id"]: release["target_commitish"] for release in found if release["draft"]}))
        return
    if sys.argv[1:] == ["packages"]:
        packages = PACKAGES
    elif len(sys.argv) == 4 and sys.argv[1] == "packages":
        release, drafts = sys.argv[2], json.loads(sys.argv[3])
        packages = missing(json.loads(api(releases(f"/{release}/assets?per_page=100"))), drafts.get(release))
    else:
        sys.exit(__doc__)

    print("Builds", ", ".join(f"{p['product']} {p['name']}" for p in packages) or "nothing")
    with open(os.environ["GITHUB_OUTPUT"], "a", encoding="utf-8") as output:
        output.write(f"packages={json.dumps(packages)}\n")


if __name__ == "__main__":
    main()
