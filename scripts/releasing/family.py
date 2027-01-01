"""The repositories of family.toml, each with a clone of its own, and what is remembered of a release.

Everything lies in one folder: FAMILY names it, without it `.scratch/family` beside this repository.
It holds the clones, the packages, the logs and state.json. Whatever is done once stands there, so a
run that was interrupted goes on where it stopped.
"""

import fcntl
import json
import os
import pathlib
import re
import shutil
import subprocess
import sys
import threading
import time
import tomllib

HERE = pathlib.Path(__file__).resolve().parent
FOLDER = pathlib.Path(os.environ.get("FAMILY") or HERE.parents[2] / ".scratch/family").resolve()
CONFIG = tomllib.loads((HERE / "family.toml").read_text())
# How long packages and what is known of steps are kept.
KEPT_DAYS = 14
OWNER, SOULSHALE = CONFIG["owner"], CONFIG["soulshale"]


class Problem(Exception):
    """What stops one repository, or everything, in words for whoever runs this."""


def run(*command, cwd=None, env=None):
    done = subprocess.run([str(c) for c in command], cwd=cwd, env=env, capture_output=True, text=True)
    if done.returncode:
        raise Problem(f"{' '.join(map(str, command))[:200]}: {(done.stderr or done.stdout).strip()[-1500:]}")
    return done.stdout.strip()


def github(path):
    """What the interface of GitHub answers, or None if there is nothing."""
    done = subprocess.run(["gh", "api", path], capture_output=True, text=True)
    if done.returncode and "HTTP 404" not in done.stderr:
        raise Problem(f"GitHub, {path}: {done.stderr.strip()}")
    return None if done.returncode else json.loads(done.stdout)


def number(version):
    return tuple(int(part) for part in version.split("."))


class State:
    """state.json, written after each step. Only one run at a time has it."""

    def __init__(self):
        FOLDER.mkdir(parents=True, exist_ok=True)
        self.lock = (FOLDER / "lock").open("w")
        try:
            fcntl.flock(self.lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            sys.exit(f"another run works in {FOLDER}")
        self.file = FOLDER / "state.json"
        self.saving = threading.Lock()
        # run: the release at hand, by repository. The others stay valid for later ones.
        self.kept = {"run": {}, "steps": {}, "released": {}}
        if self.file.is_file():
            self.kept |= json.loads(self.file.read_text())

    def __getitem__(self, name):
        return self.kept[name]

    def __setitem__(self, name, value):
        self.kept[name] = value

    def save(self):
        # Two threads have steps to write. Without indent this is one step for Python, so nothing is
        # added halfway.
        kept = json.loads(json.dumps(self.kept))
        with self.saving:
            part = self.file.with_suffix(".part")
            part.write_text(json.dumps(kept, indent=1))
            part.replace(self.file)


class Repository:
    def __init__(self, name):
        self.name, self.config = name, CONFIG[name]
        self.url = f"{OWNER}/{name}"
        self.slug = self.url.removeprefix("https://github.com/")
        self.folder = FOLDER / "repositories" / name
        self.is_library = self.config.get("library", False)
        self.is_released = self.config.get("release", True)
        self.busy = threading.RLock()
        self.is_held = name in CONFIG.get("held", [])

    def git(self, *command):
        return run("git", *command, cwd=self.folder)

    def fetch(self):
        if not (self.folder / ".git").exists():
            self.folder.parent.mkdir(parents=True, exist_ok=True)
            run("git", "clone", "--quiet", self.url, self.folder)
            # So that Cargo can take a commit from here that is not on GitHub yet (see `aside`).
            self.git("config", "uploadpack.allowAnySHA1InWant", "true")
        self.git("fetch", "--quiet", "--prune", "--tags", "--force", "origin")

    def checkout(self, commit):
        if self.git("rev-parse", "HEAD") != self.commit(commit):
            self.git("checkout", "--quiet", "--force", "--detach", commit)
        self.git("reset", "--quiet", "--hard")

    def drop_build(self):
        """What was compiled only takes room once the packages are on their shelf."""
        shutil.rmtree(self.folder / "target", ignore_errors=True)

    def commit(self, name):
        return self.git("rev-parse", "--verify", f"{name}^{{commit}}")

    def read(self, commit, path):
        return self.git("show", f"{commit}:{path}") + "\n"

    def has(self, commit, path):
        return bool(self.git("ls-tree", "--name-only", commit, "--", path))

    def contains(self, commit, other):
        """Whether `other` is part of the history of `commit`."""
        command = ["git", "merge-base", "--is-ancestor", other, commit]
        return subprocess.run(command, cwd=self.folder, capture_output=True).returncode == 0

    def versions(self):
        """The released versions, the newest first."""
        tags = self.git("tag", "--list", "v*").splitlines()
        found = [tag[1:] for tag in tags if re.fullmatch(r"v\d+\.\d+\.\d+", tag)]
        return sorted(found, key=number, reverse=True)

    def version(self, commit):
        return tomllib.loads(self.read(commit, "Cargo.toml"))["workspace"]["package"]["version"]

    def id(self, commit):
        return tomllib.loads(self.read(commit, "package/plugin.toml"))["id"]

    def pins(self, commit):
        """The commits of other repositories this one is built with, by address."""
        pins = {}
        for package in tomllib.loads(self.read(commit, "Cargo.lock"))["package"]:
            if found := re.fullmatch(r"git\+([^?#]+?)(?:\.git)?\?[^#]*#(\w+)", package.get("source", "")):
                pins.setdefault(found[1], set()).add(found[2])
        return pins


def family():
    names = [name for name, value in CONFIG.items() if isinstance(value, dict) and name not in ("tools", "together")]
    return {name: Repository(name) for name in names}


def tidy(state, repositories, dry):
    """At the end of every call, however it went: clones and what was compiled go, logs and finished
    packages stay. Only a dry run that is not over keeps its clones, without what was compiled, since
    its commits are nowhere else."""
    for repository in repositories.values():
        repository.drop_build()
        if not (dry and state["run"]):
            shutil.rmtree(repository.folder, ignore_errors=True)
    shutil.rmtree(FOLDER / "beside", ignore_errors=True)
    old = time.time() - KEPT_DAYS * 86400
    for folder in (FOLDER / "packages").glob("*"):
        if folder.suffix == ".part" or folder.stat().st_mtime < old:
            shutil.rmtree(folder)
    before = time.strftime("%Y-%m-%d", time.localtime(old))
    state["steps"] = {at: step for at, step in state["steps"].items() if step["when"] >= before}
    state.save()


def aside(repositories):
    """The environment in which Cargo takes the repositories of the family from the clones here, for a
    dry run, whose commits are not on GitHub."""
    env = {"CARGO_NET_GIT_FETCH_WITH_CLI": "true", "GIT_CONFIG_COUNT": str(len(repositories))}
    for at, repository in enumerate(repositories.values()):
        env[f"GIT_CONFIG_KEY_{at}"] = f"url.file://{repository.folder}.insteadOf"
        env[f"GIT_CONFIG_VALUE_{at}"] = repository.url
    return env
