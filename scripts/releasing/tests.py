"""Which library a plugin gets with a release: `python3 -m releasing.tests` in scripts/."""

import pathlib
import re
import tempfile
import unittest
from unittest import mock

from . import changes
from .family import OWNER, SOULSHALE

OLD, NEW = "a" * 40, "b" * 40
# The commits of the library, each with the one of Soulshale it is built for, in the order they were made.
LIBRARY = {"1" * 40: OLD, "2" * 40: OLD, "3" * 40: NEW}
RELEASED, UNRELEASED, MAIN = LIBRARY


class Fake:
    """A repository without git: what `prepare` asks of one."""

    is_released = True

    def __init__(self, folder, name, changelog, pins):
        self.name, self.url, self.is_library = name, f"{OWNER}/{name}", name == "SoulKit"
        self.folder, self.named = folder / name, pins
        self.folder.mkdir()
        (self.folder / "CHANGELOG.md").write_text(f"# Changelog\n\n{changelog}## 0.1.0 (2026-12-01)\n\n- First.\n")
        (self.folder / "Cargo.toml").write_text(f'version = "0.1.0"\n{OWNER}/SoulKit", rev = "{pins.get("SoulKit")}"\n')

    def commit(self, name):
        return RELEASED if self.is_library and name.startswith("v") else MAIN if self.is_library else "c" * 40

    def read(self, _, path):
        return (self.folder / path).read_text()

    def pins(self, commit):
        if self.is_library:
            return {SOULSHALE: {LIBRARY[commit]}}
        return {f"{OWNER}/SoulKit": {self.named["SoulKit"]}, SOULSHALE: {LIBRARY[self.named["SoulKit"]]}}

    def versions(self):
        return ["0.1.0"]

    def version(self, _):
        return "0.1.0"

    def contains(self, commit, other):
        commit, order = RELEASED if commit.startswith("v") else commit, list(LIBRARY)
        return commit in order and order.index(commit) >= order.index(other)

    def git(self, *command):
        return ""

    def checkout(self, _):
        pass


class Prepare(unittest.TestCase):
    def prepare(self, pin, changelog="## 0.2.0\n\n- Something new.\n\n"):
        """What is said of a plugin that names this library, next to a library for a newer Soulshale,
        and the commit of the library it names afterwards."""
        state = type("State", (dict,), {"save": lambda self: None})(run={}, steps={}, released={})
        with tempfile.TemporaryDirectory() as folder:
            folder = pathlib.Path(folder)
            kit = Fake(folder, "SoulKit", "## 0.2.0\n\n- A newer Soulshale.\n\n", {})
            plugin = Fake(folder, "SoulPlots", changelog, {"SoulKit": pin})
            with (
                mock.patch.object(changes, "released_soulshale", return_value=True),
                mock.patch.object(changes, "differs", return_value=True),
                mock.patch.object(changes, "raise_pins", self.raise_pins),
                mock.patch.object(changes, "commit_all", lambda r, *_: MAIN if r.is_library else "d" * 40),
            ):
                said = changes.prepare(state, {r.name: r for r in (kit, plugin)}, {}, {}, True)
            named = re.search(r'rev = "(\w+)"', (plugin.folder / "Cargo.toml").read_text())[1]
        self.assertIn("SoulKit", state["run"])
        return next((line for line in said if line.startswith("SoulPlots")), None), named, "SoulPlots" in state["run"]

    @staticmethod
    def raise_pins(repository, pins):
        for other, commit in pins.items():
            file = repository.folder / "Cargo.toml"
            file.write_text(re.sub(rf'({other.name}", rev = ")\w+', rf"\g<1>{commit}", file.read_text()))

    def test_a_plugin_for_an_older_soulshale_comes_out_with_the_released_library_it_names(self):
        said, named, is_out = self.prepare(RELEASED)
        self.assertTrue(is_out)
        self.assertEqual(named, RELEASED)
        self.assertIn(f"keeps SoulKit 0.1.0, for Soulshale {OLD[:9]}", said)

    def test_it_is_named_also_when_it_has_no_changes(self):
        said, named, is_out = self.prepare(RELEASED, "")
        self.assertFalse(is_out)
        self.assertEqual(named, RELEASED)
        self.assertIn(f"keeps SoulKit 0.1.0, for Soulshale {OLD[:9]}, no release", said)

    def test_with_a_library_that_is_not_released_it_stays_back(self):
        said, _, is_out = self.prepare(UNRELEASED)
        self.assertFalse(is_out)
        self.assertIn("not prepared, it names another commit of Soulshale than SoulKit", said)

    def test_a_plugin_for_the_same_soulshale_gets_the_new_library(self):
        said, named, is_out = self.prepare(MAIN)
        self.assertTrue(is_out)
        self.assertEqual(named, MAIN)
        self.assertNotIn("keeps", said)


if __name__ == "__main__":
    unittest.main()
