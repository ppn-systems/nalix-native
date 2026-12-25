#!/usr/bin/env python3
"""Decides which parts of .github/workflows/ci.yml have to run, as in the repository of Nalix.

The key of a shard is a hash of every tracked file that can change its result. A shard that passes saves an Actions cache
entry with that name, and a later run skips the shard when the entry exists: saved from the default branch or from the
same pull request. Any doubt runs the shard.

Usage:
  ci_plan.py          Print the plan. In the CI, also write the outputs and the summary.
  ci_plan.py NAME     Print the files that belong to one shard.

Environment: GITHUB_REPOSITORY, GITHUB_REF, GH_TOKEN, GITHUB_OUTPUT, GITHUB_STEP_SUMMARY, CI_FORCE=true (run everything),
CI_TRUST_OWN_REF=false (pull request from a fork).
"""

import fnmatch
import hashlib
import json
import os
import subprocess
import sys

# Another value makes every shard run again, for example after a change of the runner images.
SALT = "1"
DEFAULT_REF = "refs/heads/main"

NATIVE = ["clients/native/*", "tests/vectors/*"]

# Patterns of tracked files; `*` also matches `/`. A shard with `os` is a row of the matrix of the job `native`.
SHARDS = {
    "native-linux": {"os": "ubuntu-latest", "inputs": [*NATIVE, "examples/rust/*"]},
    "native-linux-arm64": {"os": "ubuntu-24.04-arm", "inputs": NATIVE},
    "native-windows": {"os": "windows-latest", "inputs": NATIVE},
    "native-macos": {"inputs": NATIVE},
    "android": {"inputs": ["clients/native/src/*", "clients/native/Cargo.*", "clients/native/build.rs"]},
    "interop": {"inputs": ["clients/*", "tests/*", "Directory.Build.props"]},
    "python": {"inputs": [
        "clients/python/*", "clients/native/src/*", "clients/native/Cargo.*", "clients/native/build.rs", "examples/python/*",
        "scripts/package-*.py"]},
    "typescript": {"inputs": ["clients/ts/*", "examples/ts/*", "tests/vectors/*"]},
    "nxproto": {"inputs": [
        "nxproto/*", "examples/*", "tests/Nalix.InteropHost/*", "scripts/generate-code.sh", "clients/*/tests/*packets/*",
        "clients/python/tests/packets*.py", "clients/native/include/*", "Directory.Build.props", ".editorconfig"]},
    # Builds what a release contains, without releasing it. On the default branch the release itself does that.
    "packages": {"inputs": [
        "scripts/package-*.py", ".github/workflows/release.yml", ".github/workflows/package.yml", "clients/python/*",
        "clients/native/Cargo.*", "clients/native/build.rs", "clients/native/include/*", "clients/native/src/ffi/*", "clients/native/tests/c/*", "nxproto/src/*.csproj",
        "nxproto/src/*/Infrastructure/Contracts/*", "Directory.Build.props"]},
    "lint": {"inputs": [".github/*", "scripts/*"]},
}

# Files that cannot change a result, unless a shard is about them.
NOT_INPUT = ["*.md", "*.png", "LICENSE", ".gitignore"]
# What defines the run itself belongs to every shard.
CI_FILES = [".github/workflows/ci.yml", ".github/scripts/*", ".github/actions/*"]


def matches(path, patterns):
    return any(fnmatch.fnmatchcase(path, pattern) for pattern in patterns)


def tracked_files():
    """Every tracked path with its git blob id."""
    listing = subprocess.run(["git", "ls-files", "-s", "-z"], check=True, capture_output=True).stdout.decode("utf-8")
    entries = (entry.split("\t", 1) for entry in listing.split("\0") if entry)
    return {path: meta.split()[1] for meta, path in entries if not matches(path, NOT_INPUT)}


def inputs(files, shard):
    return sorted(path for path in files if matches(path, SHARDS[shard]["inputs"] + CI_FILES))


def key(files, shard):
    digest = hashlib.sha256(json.dumps([SALT, shard, SHARDS[shard]], sort_keys=True).encode())
    for path in inputs(files, shard):
        digest.update(f"{path}\0{files[path]}\n".encode())
    return f"ci-pass-{shard}-{digest.hexdigest()[:32]}"


def check(files):
    """A new folder must not go unnoticed: every file has to belong to a shard or be named as one that does not."""
    everything = [pattern for shard in SHARDS.values() for pattern in shard["inputs"]] + CI_FILES
    missing = [path for path in files if not matches(path, everything)]
    if missing:
        sys.exit(f"In no shard of ci_plan.py: {', '.join(missing)}")


def passed_before(name):
    trusted = {DEFAULT_REF}
    if os.environ.get("CI_TRUST_OWN_REF", "true") == "true":
        trusted.add(os.environ.get("GITHUB_REF"))
    try:
        answer = subprocess.run(
            ["gh", "api", "-X", "GET", f"repos/{os.environ['GITHUB_REPOSITORY']}/actions/caches",
             "-f", f"key={name}", "-f", "per_page=100"], check=True, capture_output=True, timeout=30).stdout
        return any(c["key"] == name and c["ref"] in trusted for c in json.loads(answer)["actions_caches"])
    except Exception as error:
        print(f"No answer about {name}: {error}", file=sys.stderr)
        return False


def append(variable, text):
    if variable in os.environ:
        with open(os.environ[variable], "a", encoding="utf-8") as file:
            file.write(text)


def main():
    files = tracked_files()
    check(files)
    if len(sys.argv) == 2 and sys.argv[1] in SHARDS:
        print("\n".join(inputs(files, sys.argv[1])))
        return
    if len(sys.argv) != 1:
        sys.exit(__doc__)

    keys = {shard: key(files, shard) for shard in SHARDS}
    if os.environ.get("CI_FORCE") != "true" and "GITHUB_REPOSITORY" in os.environ:
        run = {shard: name for shard, name in keys.items() if not passed_before(name)}
    else:
        run = keys
    matrix = [{"name": s, "os": SHARDS[s]["os"], "key": run[s]} for s in run if "os" in SHARDS[s]]

    for shard, name in keys.items():
        print(f"{'run ' if shard in run else 'skip'}  {name}")
    append("GITHUB_OUTPUT", f"run={json.dumps(run)}\nnative={json.dumps(matrix)}\n")
    rows = "".join(f"| {s} | {'runs' if s in run else 'passed before with the same files'} |\n" for s in keys)
    append("GITHUB_STEP_SUMMARY", f"### Plan\n\n| Shard | |\n| :--- | :--- |\n{rows}\n")


if __name__ == "__main__":
    main()
