#!/usr/bin/env python3
"""The conventions no other tool checks (docs/CONVENTIONS.md). Prints every violation."""

import json
import pathlib
import re
import sys
import tomllib

from project import LOCKED, ROOT, run

MAX_LINES = 1500
# The one file that may ask for the target.
TARGET_FILE = "crates/soulkit-server/src/target.rs"
# Traces of code, texts or data that is not ours.
FOREIGN = re.compile(
    r"com\.sk89q|com\.fastasyncworldedit|com\.plotsquared|net\.minecraft\.|org\.bukkit"
    r"|GNU (Lesser |Affero )?General Public License|\b(ported|copied|translated|adapted) from\b",
    re.IGNORECASE,
)
FOREIGN_FILES = (".java", ".class", ".jar", ".kt")
# The library knows no plugin; in the repository of a plugin there is no library.
PLUGINS = re.compile(r"soul(edit|guard|plots)", re.IGNORECASE)
LIBRARY = "crates/soulkit"
# The same in every repository. SoulKit has the originals.
SHARED = [
    ".shellcheckrc",
    "clippy.toml",
    "deny.toml",
    "rust-toolchain.toml",
    "rustfmt.toml",
    "scripts/env.sh",
    "scripts/lint.py",
    "scripts/project.py",
]
CONVENTIONS = "docs/CONVENTIONS.md"

problems = []


def problem(where, what):
    problems.append(f"{where}: {what}")


def check_source(path, text):
    lines = text.splitlines()
    if len(lines) > MAX_LINES:
        problem(path, f"{len(lines)} lines, at most {MAX_LINES}")
    for number, line in enumerate(lines, 1):
        where = f"{path}:{number}"
        if re.search(r"target_arch|target_family|wasm32|cfg.*\bwasi\b", line) and path != TARGET_FILE:
            problem(where, "only soulkit-server may depend on the target")
        if re.match(r"\s*#!\[(allow|expect)", line):
            problem(where, "allow lints at the smallest place, not for a whole file")
        if path.startswith(LIBRARY) and PLUGINS.search(line):
            problem(where, "the library knows no plugin")


def check_files():
    listed = run("git", "ls-files", "--cached", "--others", "--exclude-standard").splitlines()
    for path in listed:
        file = ROOT / path
        if path.endswith(FOREIGN_FILES):
            problem(path, "no Java code or archives in this repository")
        if not file.is_file() or path.startswith("docs/") or path in ("LICENSE", "scripts/lint.py"):
            continue
        if path.endswith((".rs", ".toml", ".json", ".py", ".sh", ".md")):
            text = file.read_text()
            for number, line in enumerate(text.splitlines(), 1):
                if FOREIGN.search(line):
                    problem(f"{path}:{number}", "looks like the work of somebody else")
            if path.endswith(".rs"):
                check_source(path, text)


def check_manifests():
    for manifest in sorted([*ROOT.glob("crates/*/Cargo.toml"), *ROOT.glob("examples/*/Cargo.toml")]):
        crate = tomllib.loads(manifest.read_text())
        where = manifest.relative_to(ROOT)
        if crate.get("lints") != {"workspace": True}:
            problem(where, "needs `[lints] workspace = true`")
        if crate["package"].get("license") != {"workspace": True}:
            problem(where, "needs `license.workspace = true`")
        if re.search(r"^soulkit|-(core|commands)$", crate["package"]["name"]):
            if "#![forbid(unsafe_code)]" not in (manifest.parent / "src/lib.rs").read_text():
                problem(where, "needs `#![forbid(unsafe_code)]` in src/lib.rs")


def first_part(folder):
    """The conventions that hold for every repository."""
    return (folder / CONVENTIONS).read_text().split("\n# Part 1", 1)[-1].split("\n# Part 2", 1)[0]


def check_shared():
    """The shared files equal those of the SoulKit commit this repository builds with."""
    if not any(p["name"] == "soulkit" and "source" in p for p in LOCKED):
        return
    metadata = json.loads(run("cargo", "metadata", "--locked", "--format-version=1"))
    manifest = next(p["manifest_path"] for p in metadata["packages"] if p["name"] == "soulkit")
    original = pathlib.Path(manifest).parents[2]
    for path in SHARED:
        if (ROOT / path).read_bytes() != (original / path).read_bytes():
            problem(path, f"differs from {original / path}")
    if first_part(ROOT) != first_part(original):
        problem(CONVENTIONS, f"part 1 differs from {original / CONVENTIONS}")


check_files()
check_manifests()
check_shared()
print("\n".join(problems))
sys.exit(bool(problems))
