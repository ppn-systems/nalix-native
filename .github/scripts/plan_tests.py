#!/usr/bin/env python3
"""Tests of the scripts next to this one. Needs git, but no network."""

import re
import subprocess
import sys
import unittest
from pathlib import Path
from unittest import mock

ROOT = Path(__file__).resolve().parent.parent.parent
sys.dont_write_bytecode = True
sys.path[:0] = [str(Path(__file__).parent), str(ROOT / "scripts")]

import ci_plan
import release_plan
import version

COPIED = re.compile(r'^cp "\$work"/(\w+)/.*"\$root/(.*)"$', re.M)


def shards_of(path):
    return {shard for shard in ci_plan.SHARDS if ci_plan.inputs({path: ""}, shard)}


class CiPlanTests(unittest.TestCase):
    def test_generated_code_is_compared_when_it_changes(self):
        folders = COPIED.findall((ROOT / "scripts/generate-code.sh").read_text(encoding="utf-8"))
        self.assertEqual({language for language, _ in folders}, {"c", "rust", "ts", "python"})
        names = {"c": "packets.c", "rust": "packets.rs", "ts": "packets.ts", "python": "packets.py"}
        for language, folder in folders:
            self.assertIn("nxproto", shards_of(folder + names[language]))

    def test_the_wheels_are_tried_on_every_platform_when_they_change(self):
        for path in ("Cargo.lock", "pyproject.toml", "src/session.rs", "python/nalix/aio.py", "tests/test_session.py"):
            self.assertLessEqual({"python", "interop", "packages"}, shards_of("clients/python/" + path), path)


class VersionTests(unittest.TestCase):
    def test_versions_are_those_every_registry_takes(self):
        for number in ("1.2.3", "1.2.3-alpha.1", "1.2.3-beta.12", "1.2.3-rc.1"):
            self.assertRegex(number, f"^{version.NUMBER}$")
        for number in ("1.2.3-next.1", "1.2.3-rc.1.2", "1.2.3-beta", "1.2.3-dev.1", "1.2.3-rc.01"):
            self.assertNotRegex(number, f"^{version.NUMBER}$")


class ReleasePlanTests(unittest.TestCase):
    def wheels(self, number):
        output = subprocess.CompletedProcess([], 0, stdout=number + "\n")
        with mock.patch("subprocess.run", return_value=output):
            return {name for p in release_plan.PACKAGES if p["product"] == "python" for name in release_plan.files_of(p)}

    def test_wheels_have_the_names_that_maturin_gives_them(self):
        for number, python in (("1.0.0", "1.0.0"), ("1.0.0-alpha.2", "1.0.0a2"), ("1.0.0-beta.1", "1.0.0b1"), ("1.0.0-rc.10", "1.0.0rc10")):
            self.assertEqual(self.wheels(number), {f"nalix-{python}-cp310-abi3-{platform}.whl" for platform in (
                "manylinux_2_28_x86_64", "manylinux_2_28_aarch64", "win_amd64", "macosx_11_0_arm64", "macosx_11_0_x86_64")})

    def test_only_what_is_out_of_date_leaves_the_draft(self):
        current = sorted(self.wheels("1.0.0"))
        names = [*current[1:], "nalix-0.9.0-cp310-abi3-win_amd64.whl", "libnalix-win-x64.zip"]
        assets = [{"name": name, "id": i, "state": "uploaded"} for i, name in enumerate(names)]
        with (
            mock.patch.dict("os.environ", GITHUB_REPOSITORY="o/r"),
            mock.patch.object(release_plan, "python_version", return_value="1.0.0"),
            mock.patch.object(release_plan, "is_unchanged", side_effect=lambda product, _: product == "python"),
            mock.patch.object(release_plan, "api") as api,
            mock.patch("builtins.print"),
        ):
            packages = release_plan.missing(assets, "abc")
        self.assertEqual([call.args[-1] for call in api.call_args_list], ["repos/o/r/releases/assets/4", "repos/o/r/releases/assets/5"])
        # The one for macOS that is missing brings the other along, because they are built together.
        self.assertEqual([p["name"] for p in packages if p["product"] == "python"], ["osx"])


if __name__ == "__main__":
    unittest.main()
