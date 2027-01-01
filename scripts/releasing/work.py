"""Builds and tries the packages of a release. Each step is done once for the same content."""

import contextlib
import gzip
import hashlib
import io
import json
import os
import pathlib
import platform
import re
import resource
import shutil
import signal
import socket
import subprocess
import tarfile
import tempfile
import threading
import time
import tomllib
import urllib.request
from concurrent.futures import ThreadPoolExecutor

from .changes import obstacles
from .family import CONFIG, FOLDER, SOULSHALE, Problem, run

# What would let the tests take something else than the release and the released server.
FOREIGN = ["SERVER", "LAYER", "SOULSHALE", "WASM_LAYER", "PLUGIN", "CHECK_ALL", "SKIP_BUILD", "CARGO_TARGET_DIR", "SOULGUARD_SOURCE"]
MINUTES = 50
BUILD_MINUTES = 150
LANDING_MINUTES = 90
# What compiling for all systems takes at most, with some left for others on the machine.
FREE_GB = 40
# The compiled crates of two releases, with room for another Soulshale.
CACHE_SIZE = "10G"
SAYS_WHY = re.compile(r"^(FAIL|error|MISSING|missing)|panicked at|not ok\b|^Traceback|^\w*Error\b")


def digest(path):
    with path.open("rb") as file:
        return hashlib.file_digest(file, "sha256").hexdigest()


def digests(folder):
    return {str(f.relative_to(folder)): digest(f) for f in sorted(folder.rglob("*")) if f.is_file()}


def soulshale(repository, commit):
    """The release of Soulshale the scripts of this commit start, and of Minecraft."""
    server = repository.read(commit, "scripts/server.py")
    return tuple(re.search(rf'^{word} = "(.+)"', server, re.MULTILINE)[1] for word in ("RELEASE", "GAME"))


def age(release):
    """To compare releases of Soulshale: 0.1.0-beta.9 is before 0.1.0-beta.10, and that before 0.1.0."""
    version, _, early = release[0].partition("-")
    return [int(n) for n in version.split(".")], not early, [int(n) for n in re.findall(r"\d+", early)]


def key(*parts):
    return hashlib.sha256(json.dumps(parts, sort_keys=True).encode()).hexdigest()[:20]


def java():
    """A JDK of version 25 or newer. Without one the tests would leave out the plugins in Java."""
    for name in ("SOULSHALE_JAVA_HOME", "JAVA_HOME"):
        home = os.environ.get(name)
        if home and (pathlib.Path(home) / "bin/javac").is_file():
            said = subprocess.run([f"{home}/bin/javac", "-version"], capture_output=True, text=True).stdout
            if (found := re.search(r"javac (\d+)", said)) and int(found[1]) >= 25:
                return home
    raise Problem("JAVA_HOME has to name a JDK of version 25 or newer, else the tests leave out the plugins in Java")


def enough_room():
    """Before anything begins, since a full disk would end it halfway."""
    free = shutil.disk_usage(FOLDER).free / 1e9
    if free < FREE_GB:
        raise Problem(f"only {free:.0f} GB are free at {FOLDER}, and a release needs {FREE_GB}: make room, then call this again")


class Work:
    def __init__(self, state, repositories, dry, more_env):
        self.state, self.repositories, self.dry = state, repositories, dry
        self.profile = os.environ.get("PROFILE", "release")
        self.steps = []
        # Why the plugins could not be tried together.
        self.trouble = None
        # Packages are built beside the tests, so a run that ends has more than one command to end.
        self.running, self.ending, self.starting = set(), False, threading.Lock()
        self.cache = {}
        # Tests and builds run the code of others.
        tokens = ["CARGO_REGISTRY_TOKEN", *(r.config["crates"] for r in repositories.values() if r.config.get("crates"))]
        self.env = {name: value for name, value in os.environ.items() if name not in [*FOREIGN, *tokens]} | more_env
        # The tests open many files, and many systems allow a program few of them at first.
        most = resource.getrlimit(resource.RLIMIT_NOFILE)[1]
        soft = most if most != resource.RLIM_INFINITY and most < 65536 else 65536
        resource.setrlimit(resource.RLIMIT_NOFILE, (soft, most))

    # ---- steps

    def command(self, repository, what, command, env, minutes):
        """Runs a command in the clone, with its output in a log of its own. Returns whether it went
        well, its seconds and the log. HEAVY_RUN_GATE can name a program that waits until the machine
        has the memory for what stands behind its word `run`."""
        log = FOLDER / "logs" / f"{repository.name}-{re.sub(r'[^A-Za-z0-9]+', '-', what).strip('-')[:80]}.log"
        log.parent.mkdir(exist_ok=True)
        gate = [os.environ["HEAVY_RUN_GATE"], "run"] if os.environ.get("HEAVY_RUN_GATE") else []
        # The check finds its crates where the check before landing has left them.
        cache = {} if what == "check.sh" else self.cache
        began = time.monotonic()
        with log.open("w") as file:
            with self.starting:
                if self.ending:
                    raise Problem("the run has ended")
                print(f"{time.strftime('%H:%M')}  {repository.name}: {what} …", flush=True)
                process = subprocess.Popen(
                    [*gate, *command], cwd=repository.folder, env=self.env | cache | env, stdin=subprocess.DEVNULL,
                    stdout=file, stderr=subprocess.STDOUT, start_new_session=True,
                )  # fmt: skip
                self.running.add(process)
            try:
                code = process.wait(minutes * 60)
            except subprocess.TimeoutExpired:
                file.write(f"\nerror: not done after {minutes} minutes\n")
                code = None
            finally:
                end_group(process)
                self.running.discard(process)
        if self.ending:
            raise Problem("the run has ended")
        seconds = round(time.monotonic() - began)
        print(f"{time.strftime('%H:%M')}  {repository.name}: {what}: {'ok' if code == 0 else 'FAILED'} ({seconds} s)", flush=True)
        return code == 0, seconds, log

    def once(self, repository, commit, name, content, act, made=None):
        """A step of this content, unless it went well before. `act` returns what `command` does, and
        `made` is the folder it leaves behind, without which it is not done."""
        at = key(repository.name, name, content)
        step = self.state["steps"].get(at)
        if not step or not step["ok"] or (made and not made.is_dir()):
            ok, seconds, log = act()
            step = {"repository": repository.name, "commit": commit, "name": name, "ok": ok, "seconds": seconds, "log": str(log)}
            step["when"] = time.strftime("%Y-%m-%d %H:%M")
            self.state["steps"][at] = step
            self.state.save()
        self.steps.append(step)
        return step["ok"]

    @contextlib.contextmanager
    def own_cache(self):
        """A compiler cache that only releases use. One that is shared with the daily work has long
        dropped the crates of the last release when the next one comes."""
        sccache = os.environ.get("RUSTC_WRAPPER", shutil.which("sccache"))
        if not sccache or "sccache" not in subprocess.run([sccache, "--version"], capture_output=True, text=True).stdout:
            yield
            return
        with socket.socket() as free:
            free.bind(("127.0.0.1", 0))
            port = free.getsockname()[1]
        cache = {"SCCACHE_DIR": str(FOLDER / "cache"), "SCCACHE_CACHE_SIZE": CACHE_SIZE, "SCCACHE_SERVER_PORT": str(port)}
        # Its server ends with this run, and nothing may start it again. No script may read a profile that
        # names the shared cache.
        cache |= {"SCCACHE_IDLE_TIMEOUT": "0", "SCCACHE_KEEPER": "none", "BASH_ENV": ""}

        def server(word):
            # Compilers have the level of their server, and builds go behind the work of people.
            return subprocess.run(["nice", "-n", "10", sccache, word], env=self.env | cache, capture_output=True).returncode

        if server("--start-server") == 0:
            self.cache = cache
        try:
            yield
        finally:
            if self.cache:
                server("--stop-server")
            self.cache = {}

    # ---- packages

    def shelf(self, repository, commit, kind):
        return FOLDER / "packages" / f"{repository.name}-{commit[:12]}-{kind}"

    @contextlib.contextmanager
    def filled(self, folder):
        """A new folder that only gets its name once everything is in it."""
        part = folder.with_name(folder.name + ".part")
        shutil.rmtree(part, ignore_errors=True)
        part.mkdir(parents=True)
        yield part
        part.rename(folder)

    def build(self, repository, commit):
        """The packages for all systems, from exactly this commit. Returns whether they are there."""
        folder = self.shelf(repository, commit, self.profile)

        @holding(repository)
        def act():
            repository.checkout(commit)
            shutil.rmtree(repository.folder / "dist", ignore_errors=True)
            done = self.command(repository, "packages", ["scripts/release.sh"], {"PROFILE": self.profile}, BUILD_MINUTES)
            if done[0]:
                shutil.rmtree(folder, ignore_errors=True)
                with self.filled(folder) as part:
                    shutil.copytree(repository.folder / "dist/release", part, dirs_exist_ok=True)
                    (part / "TITLE").write_text(run("python3", "scripts/release.py", "title", cwd=repository.folder))
                # Nothing later goes on from it, and the packages of others are built meanwhile.
                repository.drop_build()
            return done

        if folder.is_dir():
            wrong = subprocess.run(["sha256sum", "--check", "--quiet", "SHA256SUMS"], cwd=folder, capture_output=True, text=True)
            if wrong.returncode:
                raise Problem(f"{folder} has changed: {wrong.stdout.strip()}")
        return self.once(repository, commit, f"packages ({self.profile})", [commit, self.profile], act, folder)

    def outfit(self, repository, commit, packages):
        """What the tests need besides these packages of the release: other plugins, the WASM build where
        a release has none, and what is lent to the tests of others."""
        folder = self.shelf(repository, commit, "tests")
        config = repository.config
        needs_wasm = repository.has(commit, "package/wasm-plugin.toml")
        needs_wasm = needs_wasm and not (packages and (packages / f"{repository.id(commit)}.wasm").is_file())

        @holding(repository)
        def act():
            repository.checkout(commit)
            dist = repository.folder / "dist"
            shutil.rmtree(dist, ignore_errors=True)
            builds = [(plugin, []) for plugin in config.get("examples", [])] + [(p, ["--native"]) for p in config.get("native", [])]
            if needs_wasm:
                builds.append((None, ["--wasm"]))
            # Before its first release others can only be tried beside what is built here.
            if not repository.is_released or not repository.versions():
                builds.append((None, ["--native"]))
            parts = ["set -e"]
            parts += [f"{f'PLUGIN={plugin} ' if plugin else ''}scripts/package.sh {' '.join(only)}" for plugin, only in builds]
            parts += [f"(. scripts/env.sh && cargo {words})" for words in config.get("cargo", [])]
            done = self.command(repository, "what the tests need", ["bash", "-c", "\n".join(parts)], {"PROFILE": "trial"}, BUILD_MINUTES)
            if done[0]:
                shutil.rmtree(folder, ignore_errors=True)
                with self.filled(folder) as part:
                    (part / "dist").mkdir()
                    for file in dist.glob("*.*"):
                        shutil.copy2(file, part / "dist")
                    for source, target in config.get("lend", {}).items():
                        (part / "lent" / target).parent.mkdir(parents=True, exist_ok=True)
                        shutil.copy2(repository.folder / source, part / "lent" / target)
                    for target, text in config.get("written", {}).items():
                        (part / "lent" / target).parent.mkdir(parents=True, exist_ok=True)
                        (part / "lent" / target).write_text(text.lstrip())
            return done

        # What builds this can have changed with family.toml.
        return self.once(repository, commit, "what the tests need", [commit, config, needs_wasm], act, folder)

    def download(self, repository, version):
        """The packages of a released version."""
        folder = FOLDER / "packages" / f"{repository.name}-v{version}"
        if not folder.is_dir():
            with self.filled(folder) as part:
                run("gh", "release", "download", f"v{version}", "--repo", repository.slug, "--dir", part)
                run("sha256sum", "--check", "--quiet", "SHA256SUMS", cwd=part)
        return folder

    def chosen(self, repository):
        """What stands for this repository beside the others: the new packages if they are green, else
        the released ones, else what main is. Commit and folders."""
        entry = self.state["run"].get(repository.name)
        if entry and entry.get("green"):
            commit = entry["commit"]
            folder = self.shelf(repository, commit, self.profile)
        elif repository.is_released and repository.versions():
            commit = repository.commit(f"v{repository.versions()[0]}")
            folder = self.download(repository, repository.versions()[0])
        else:
            commit, folder = repository.commit("origin/main"), None
        if not self.outfit(repository, commit, folder):
            raise Problem(f"{repository.name}: what the tests need could not be built, see logs/")
        with repository.busy:
            repository.drop_build()
        tests = self.shelf(repository, commit, "tests")
        return commit, [f for f in (tests / "dist", tests / "lent", folder) if f and f.is_dir()]

    def beside(self, test, repository):
        """The folder {family} for a test, and what is in it."""
        folder = FOLDER / "beside"
        shutil.rmtree(folder, ignore_errors=True)
        folder.mkdir()
        for name in test.get("beside", []):
            other = self.repositories[name]
            id = other.id(self.chosen(other)[0])
            for source in self.chosen(other)[1]:
                # Of its packages only its own and what it lends: the examples are for its own tests.
                for file in source.rglob("*"):
                    if file.is_file() and (source.name == "lent" or file.name in (f"{id}.soul", f"{id}.wasm")):
                        target = folder / file.relative_to(source)
                        target.parent.mkdir(parents=True, exist_ok=True)
                        shutil.copy2(file, target)
        return folder

    # ---- tests

    def tool(self, name, repository, commit):
        """A program of [tools], got once."""
        config = CONFIG["tools"][name]
        if crate := config.get("crate"):
            pin = next(iter(repository.pins(commit)[SOULSHALE]))
            root = FOLDER / "tools" / f"{name}-{pin[:12]}"
            if not (root / "bin" / crate).is_file():
                command = ["cargo", "install", "--quiet", "--locked", "--debug", "--git", SOULSHALE, "--rev", pin, "--root", str(root), crate]
                ok, _, log = self.command(repository, f"the program {name}", command, {}, BUILD_MINUTES)
                if not ok:
                    raise Problem(f"{name} could not be built: {log}")
            return root / "bin" / crate
        if package := config.get("npm"):
            root = FOLDER / "tools" / f"{name}-{config['version']}"
            folder = root / "node_modules" / package
            # Installing what is there takes a moment; the browsers lie in a folder of their own.
            lines = f"npm install --silent --no-save --prefix '{root}' {package}@{config['version']} && node '{folder}/cli.js' install {' '.join(config['browsers'])}"
            ok, _, log = self.command(repository, f"the package {name}", ["bash", "-c", lines], {}, MINUTES)
            if not ok:
                raise Problem(f"{name} could not be installed: {log}")
            return folder
        tag = config.get("tag")
        if not tag:
            tag = "-mc".join(soulshale(repository, commit))
        file = FOLDER / "tools" / f"{name}-{tag}"
        if not file.is_file():
            file.parent.mkdir(exist_ok=True)
            part = file.with_suffix(".part")
            part.write_bytes(from_image(config["image"], tag, config["file"]))
            part.chmod(0o755)
            part.rename(file)
        return file

    def layer(self, repository, commit):
        """The released WebAssembly layer for this commit, got once. Otherwise every server of the tests
        gets it by itself, and one failed download among dozens is a red test."""
        locked = tomllib.loads(repository.read(commit, "Cargo.lock"))["package"]
        version = next(p["version"] for p in locked if p["name"] == "soulshale-wasm-guest")
        folder = FOLDER / "tools" / f"layer-{version}"
        if not folder.is_dir():
            name = f"wasm-{version}-{platform.machine()}-unknown-linux-gnu.tar.gz"
            with self.filled(folder) as part, tempfile.TemporaryDirectory(dir=FOLDER) as got:
                slug = f"{SOULSHALE}-wasm".removeprefix("https://github.com/")
                run("gh", "release", "download", f"v{version}", "--repo", slug, "--dir", got, "--pattern", name, "--pattern", "SHA256SUMS")
                run("sha256sum", "--check", "--quiet", "--ignore-missing", "SHA256SUMS", cwd=got)
                with tarfile.open(f"{got}/{name}") as archive:
                    archive.extractall(f"{got}/layer", filter="data")
                inside = next(pathlib.Path(got, "layer").rglob("plugin.toml")).parent
                shutil.copytree(inside, part, dirs_exist_ok=True)
        return folder

    def server(self, repository, commit):
        """The program of the server that the scripts of this commit get and check."""
        file = FOLDER / "tools" / f"soulshale-{'-mc'.join(soulshale(repository, commit))}"
        if not file.is_file():
            repository.checkout(commit)
            got = run("python3", "-c", "import server; print(server.server_program())", cwd=repository.folder / "scripts", env=self.env)
            file.parent.mkdir(exist_ok=True)
            part = file.with_suffix(".part")
            shutil.copy2(got.splitlines()[-1], part)
            part.rename(file)
        return file

    def test(self, repository, commit, test, packages):
        """One test with exactly these packages. Returns whether it is green."""
        family = self.beside(test, repository)
        name = test["run"] + (" (WASM beside)" if ".wasm" in json.dumps(test.get("env", {})) else "")
        content = [commit, test, digests(packages) if packages else None, digests(family)]

        @holding(repository)
        def act():
            if not self.outfit(repository, commit, packages):
                return False, 0, FOLDER / "logs"
            repository.checkout(commit)
            # The examples of Cargo lie in its folder, which another commit may have used since.
            for words in repository.config.get("cargo", []):
                run("bash", "-c", f". scripts/env.sh && cargo {words}", cwd=repository.folder, env=self.env)
            for line in repository.config.get("before", []):
                run("bash", "-c", line, cwd=repository.folder, env=self.env)
            folders = {name: other.folder for name, other in self.repositories.items()}
            for other in self.repositories.values():
                if f"{{{other.name}}}" in json.dumps(test.get("env", {})):
                    other.checkout(self.chosen(other)[0])
            env = {}
            for word, value in test.get("env", {}).items():
                value = value.replace("{family}", str(family))
                value = re.sub(r"\{tool:(\w+)\}", lambda m: str(self.tool(m[1], repository, commit)), value)
                env[word] = re.sub(r"\{(\w+)\}", lambda m: str(folders[m[1]]), value)
            dist = repository.folder / "dist"
            shutil.rmtree(dist, ignore_errors=True)
            shutil.copytree(self.shelf(repository, commit, "tests") / "dist", dist)
            shipped = {} if not packages else {f.name: digest(f) for f in packages.glob("*.*") if f.suffix in (".soul", ".wasm")}
            for file in shipped:
                shutil.copy2(packages / file, dist / file)
            env |= {"PROFILE": "trial", "JAVA_HOME": java()}
            if newest := test.get("server"):
                program = self.server(self.repositories[newest], self.state["run"][newest]["commit"])
                env |= {"SERVER": str(program), "SOULSHALE": str(program)}
            # All plugins together get it from the server, as people do.
            if test["run"] != CONFIG["together"]["run"]:
                env["LAYER"] = str(self.layer(repository, commit))
            if not test.get("own"):
                env["SKIP_BUILD"] = "1"
            words = test["run"].split()
            # Not every script is marked as a program.
            command = ["bash" if words[0].endswith(".sh") else "python3", f"scripts/{words[0]}", *words[1:]]
            done = self.command(repository, name, command, env, test.get("minutes", MINUTES))
            if not test.get("own") and words[0] != "check.sh" and any(digest(dist / f) != sum for f, sum in shipped.items()):
                raise Problem(f"{repository.name}: {name} has built packages of its own in place of those of the release")
            return done

        return self.once(repository, commit, name, content, act)

    # ---- the release at hand

    def land(self):
        """Waits until what was prepared is on main, and settles the commit of each repository."""
        for name, entry in self.state["run"].items():
            if entry.get("published"):
                continue
            repository = self.repositories[name]
            until = time.monotonic() + LANDING_MINUTES * 60
            while True:
                repository.fetch()
                if self.dry or entry["from"] != "main":
                    head = entry["prepared"] if self.dry else repository.commit(f"origin/{entry['from']}")
                    break
                head = repository.commit("origin/main")
                if repository.contains(head, entry["prepared"]):
                    break
                if time.monotonic() > until:
                    raise Problem(f"{name}: {entry['prepared'][:9]} is not on main, hand its branch over for landing")
                print(f"{time.strftime('%H:%M')}  {name}: waits for {entry['prepared'][:9]} on main", flush=True)
                time.sleep(30)
            # Main may go on meanwhile. What is built stays, unless something was red with it.
            red = any(s["commit"] == entry.get("commit") and not s["ok"] for s in self.state["steps"].values())
            if "commit" not in entry or (red and head != entry["commit"]):
                entry["commit"] = head
                entry.pop("green", None)
            if repository.version(entry["commit"]) != entry["version"]:
                raise Problem(f"{name}: {entry['commit'][:9]} has version {repository.version(entry['commit'])}, not {entry['version']}")
        self.state.save()

    def coming(self):
        return {n: e["commit"] for n, e in self.state["run"].items() if self.repositories[n].is_library and e.get("green")}

    def is_free(self, repository, entry, coming):
        """Whatever it names has to be released or, by `coming`, come out before it."""
        blocked = obstacles(self.state, self.repositories, repository, entry["commit"], coming)
        if blocked := [why for why in blocked if " failed on " not in why]:
            raise Problem("; ".join(blocked))

    def each(self, act):
        """Does something for each repository of the release that nothing holds back."""
        for name, repository in self.repositories.items():
            entry = self.state["run"].get(name)
            if not entry or entry.get("published"):
                continue
            entry.pop("why", None)
            try:
                self.is_free(repository, entry, self.coming())
                act(repository, entry)
            except Problem as problem:
                entry["why"] = str(problem)
                entry.pop("green", None)
            self.state.save()

    def build_all(self):
        """The packages alone. Whether the library is green is only known after its tests."""
        for name, entry in self.state["run"].items():
            repository = self.repositories[name]
            if entry.get("published") or repository.is_library:
                continue
            entry.pop("why", None)
            try:
                if not self.build(repository, entry["commit"]):
                    raise Problem("the packages could not be built")
            except Problem as problem:
                entry["why"] = str(problem)
            self.state.save()

    @contextlib.contextmanager
    def ahead(self):
        """Builds the packages one after another beside the tests, which mostly wait for their servers.
        Gives for each plugin what says whether its packages are there, once they are."""
        # As if the library were green. If it is not, the builds end with the run.
        coming = {n: e["commit"] for n, e in self.state["run"].items() if self.repositories[n].is_library}

        def act(repository, entry):
            self.is_free(repository, entry, coming)
            if not self.build(repository, entry["commit"]):
                return False
            # Its tests try it again if this is red, and say so.
            self.outfit(repository, entry["commit"], self.shelf(repository, entry["commit"], self.profile))
            return True

        lane = ThreadPoolExecutor(1)
        try:
            yield {
                name: lane.submit(act, self.repositories[name], dict(entry))
                for name in self.repositories
                if (entry := self.state["run"].get(name)) and not entry.get("published") and not self.repositories[name].is_library
            }
        finally:
            lane.shutdown(wait=False, cancel_futures=True)
            with self.starting:
                self.ending = True
                left = list(self.running)
            for process in left:
                end_group(process)
            lane.shutdown()
            self.ending = False

    def test_all(self):
        with self.own_cache(), self.ahead() as built:
            return self.tested(built)

    def tested(self, built):
        def act(repository, entry):
            commit, packages = entry["commit"], None
            entry.pop("green", None)
            if not repository.is_library:
                if not built[repository.name].result():
                    raise Problem("the packages could not be built")
                packages = self.shelf(repository, commit, self.profile)
            red = [test["run"] for test in repository.config["tests"] if not self.test(repository, commit, test, packages)]
            if red:
                raise Problem(f"red: {', '.join(red)}")
            entry["green"] = True
            repository.drop_build()

        self.each(act)
        try:
            return self.together()
        except Problem as problem:
            self.trouble = str(problem)
            return False

    def together(self):
        """All packages on one server: the new ones that are green, and the released ones of the others."""
        green = [name for name, e in self.state["run"].items() if e.get("green") and not self.repositories[name].is_library]
        if not any(not self.state["run"][name].get("published") for name in green):
            return True
        test = CONFIG["together"]
        repository = self.repositories[test["repository"]]
        entry = self.state["run"].get(repository.name, {})
        commit, folders = self.chosen(repository)
        # Newer trials fit released packages as well, unless main is what has just failed.
        scripts = commit if entry else repository.commit("origin/main")
        # The new plugins may need a newer Soulshale than those trials name. Whether what is released of
        # the others still runs there is seen here, as people will who update only what is new.
        newest = max(green, key=lambda name: age(soulshale(self.repositories[name], self.state["run"][name]["commit"])))
        needed = soulshale(self.repositories[newest], self.state["run"][newest]["commit"])
        if age(needed) > age(soulshale(repository, scripts)):
            test = test | {"server": newest, "soulshale": needed}
        return self.test(repository, scripts, test, folders[-1])

    def said(self, step):
        log = pathlib.Path(step["log"])
        return log.read_text(errors="replace").splitlines() if log.is_file() else []

    def why(self, step):
        """The lines of a log that say what went wrong."""
        lines = self.said(step)
        found = [line[:240] for line in lines if SAYS_WHY.search(line) and not line.startswith("ok")]
        return found[:5] or [line[:240] for line in lines[-3:]]


def holding(repository):
    """Only one thread at a time works in a clone."""

    def wrap(act):
        def held():
            with repository.busy:
                return act()

        return held

    return wrap


def end_group(process):
    """Servers and compilers a step leaves behind would disturb the next one."""
    for sign, patience in ((signal.SIGTERM, 20), (signal.SIGKILL, 5)):
        with contextlib.suppress(ProcessLookupError, PermissionError):
            os.killpg(process.pid, sign)
        with contextlib.suppress(subprocess.TimeoutExpired):
            process.wait(patience)
            return


def from_image(image, tag, name):
    """A file from an image of Docker Hub, without Docker."""
    pull = f"https://auth.docker.io/token?service=registry.docker.io&scope=repository:{image}:pull"
    with urllib.request.urlopen(pull) as answer:
        token = json.load(answer)["token"]

    def fetch(kind, reference, accept):
        address = f"https://registry-1.docker.io/v2/{image}/{kind}/{reference}"
        request = urllib.request.Request(address, headers={"Accept": accept})
        # Not handed on to where the registry sends us for the content.
        request.add_unredirected_header("Authorization", f"Bearer {token}")
        with urllib.request.urlopen(request) as answer:
            content = answer.read()
        if reference.startswith("sha256:") and hashlib.sha256(content).hexdigest() != reference[7:]:
            raise Problem(f"{image}: {reference} is not what the registry has sent")
        return content

    kinds = "application/vnd.oci.image.index.v1+json, application/vnd.docker.distribution.manifest.list.v2+json"
    machine = {"x86_64": "amd64", "aarch64": "arm64"}.get(platform.machine(), platform.machine())
    listed = json.loads(fetch("manifests", tag, kinds))["manifests"]
    own = next(m for m in listed if m["platform"]["architecture"] == machine)
    layers = json.loads(fetch("manifests", own["digest"], own["mediaType"]))["layers"]
    for layer in reversed(layers):
        content = fetch("blobs", layer["digest"], "*/*")
        content = gzip.decompress(content) if content[:2] == b"\x1f\x8b" else content
        with tarfile.open(fileobj=io.BytesIO(content)) as archive:
            for member in archive:
                if member.isfile() and pathlib.PurePath(member.name).name == name:
                    return archive.extractfile(member).read()
    raise Problem(f"{image}:{tag} has no {name}")
