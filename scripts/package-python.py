#!/usr/bin/env python3
"""Builds the wheel of the Python client for one target. Needs maturin.

Usage: scripts/package-python.py <Rust target> <platform tag of the wheel> <output directory>
"""

import importlib.util
import shutil
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
PACKAGE = ROOT / "clients/python"


def package_native():
    spec = importlib.util.spec_from_file_location("package_native", ROOT / "scripts/package-native.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def main():
    if len(sys.argv) != 4:
        raise SystemExit(__doc__)
    target, platform, output = sys.argv[1], sys.argv[2], Path(sys.argv[3]).resolve()

    shutil.copy(ROOT / "LICENSE", PACKAGE)
    licenses = package_native().third_party_licenses(target, PACKAGE)
    (PACKAGE / "THIRD-PARTY-LICENSES.txt").write_text(licenses, encoding="utf-8")

    command = ["maturin", "build", "--release", "--locked", "--target", target, "--out", output]
    if "linux" in platform:
        command += ["--compatibility", platform.replace("_x86_64", "").replace("_aarch64", "")]
    subprocess.run(command, cwd=PACKAGE, check=True)

    wheels = list(output.glob(f"nalix-*-cp310-abi3-{platform}.whl"))
    if len(wheels) != 1:
        raise SystemExit(f"Expected one wheel for {platform}, found {[wheel.name for wheel in output.iterdir()]}")
    print(wheels[0])


if __name__ == "__main__":
    main()
