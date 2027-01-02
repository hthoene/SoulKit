#!/usr/bin/env python3
"""A real Soulshale server with the example, in a new world below target/server.

usage: server.py run [--wasm]                     starts it with its console; `stop` ends it
       server.py test                             tries both builds: commands, texts, settings
       server.py measure [--wasm] <command>...    tick time and peak memory after each command

Builds the packages first; SKIP_BUILD=1 uses those in dist/. By starting the server you accept
Minecraft's EULA (https://aka.ms/MinecraftEULA). `measure` needs Linux. If LOADBOT names the
program of Soulshale's tools/loadbot, `test` also joins as a player, who sets a warp, gets it
suggested, answers questions and travels. SOULSHALE names another program of the server than the
pinned release, and WASM_LAYER the folder of a WebAssembly layer to use instead of its own.
"""

import atexit
import fcntl
import hashlib
import json
import os
import pathlib
import platform
import re
import shutil
import signal
import socket
import struct
import subprocess
import sys
import threading
import time
import urllib.request

from project import ID, ROOT, TARGET, VERSION, WASM_WAITS

RELEASE = "0.1.0-beta.45"
GAME = "26.4.1"
BUILDS = {
    ("Linux", "x86_64"): ("linux-x86_64-gnu", "c95b0c24a7ef9838c73d411e102548a44eee24417ece2033482ab1e4b23466df"),
    ("Linux", "aarch64"): ("linux-aarch64-gnu", "b722d155b218013021b780fa8dcb8255809da53911ff3e10e4aafdab3f5d19ad"),
    ("Darwin", "arm64"): ("macos-aarch64", "a8c731933e1b5124273198d71f2db660850a857c3f8df477b3b9cf9b4f6101c6"),
    ("Darwin", "x86_64"): ("macos-x86_64", "8e1ea6c6821c8553ea21bfdc0b5df27ddca5fdabfebf07a91c1143405dd737ec"),
}
SETTINGS = """online-mode=false
level-type=minecraft\\:flat
level-seed=1
gamemode=creative
allow-flight=true
spawn-protection=0
spawn-monsters=false
max-tick-time=-1
pause-when-empty-seconds=-1
"""
CACHE = pathlib.Path(os.environ.get("XDG_CACHE_HOME") or pathlib.Path.home() / ".cache") / "soulshale-plugin-tools"
START_SECONDS = 120
STOP_SECONDS = 60
# Somebody who has never been on the server.
ABSENT = "00000000-0000-4000-8000-000000000001"


def server_program():
    """The pinned release, downloaded once and checked, or the program SOULSHALE names."""
    if own := os.environ.get("SOULSHALE"):
        return pathlib.Path(own).resolve()
    key = (platform.system(), platform.machine())
    if key not in BUILDS:
        sys.exit(f"no server build for {key}")
    build, sha256 = BUILDS[key]
    name = f"soulshale-{RELEASE}-mc{GAME}-{build}"
    program = CACHE / name
    if not program.exists():
        CACHE.mkdir(parents=True, exist_ok=True)
        url = f"https://github.com/hthoene/soulshale/releases/download/v{RELEASE}%2Bmc{GAME}/{name}"
        print(f"downloading {url}", flush=True)
        with urllib.request.urlopen(url) as answer:
            content = answer.read()
        if hashlib.sha256(content).hexdigest() != sha256:
            sys.exit(f"{name}: the download has another SHA-256 than expected")
        part = program.with_suffix(f".{os.getpid()}")
        part.write_bytes(content)
        part.chmod(0o755)
        part.replace(program)
    return program


def release():
    """The version of the server that is tried."""
    if not os.environ.get("SOULSHALE"):
        return RELEASE
    said = subprocess.run([server_program(), "--version"], capture_output=True, text=True).stdout
    return said.split()[1]


STARTED = []


@atexit.register
def end_servers():
    """Left behind, one would go on saving into the folder of the next one, whose own save fails."""
    for process in STARTED:
        process.kill()
    for process in STARTED:
        process.wait(5)


def end_by_signal(number, _):
    end_servers()
    # At once: the other threads would go on with their trials first.
    os._exit(128 + number)


signal.signal(signal.SIGTERM, end_by_signal)


class Server:
    """A running server; its console output is kept in console.log and in `lines`."""

    def __init__(self, wasm, console=False):
        plugins = "plugins/wasm" if wasm else "plugins"
        files = [ROOT / "dist" / f"{ID}.{'wasm' if wasm else 'soul'}"]
        if wasm and (layer := os.environ.get("WASM_LAYER")):
            files += pathlib.Path(layer).iterdir()
        self.start("wasm" if wasm else "native", {plugins: files}, console)

    def start(self, name, files, console=False, wait=START_SECONDS):
        """In a folder with this name; `files` says what is copied into which folder below it."""
        self.folder = TARGET / "server" / name
        self.claim().close()
        # Minecraft's data stays unpacked for the next start, everything else is new.
        for entry in self.folder.glob("*"):
            if entry.name != "cache":
                shutil.rmtree(entry) if entry.is_dir() else entry.unlink()
        for place, sources in files.items():
            (self.folder / place).mkdir(parents=True, exist_ok=True)
            for source in sources:
                if source.is_dir():
                    shutil.copytree(source, self.folder / place / source.name)
                else:
                    shutil.copy(source, self.folder / place)
        with socket.socket() as free, socket.socket() as other:
            free.bind(("127.0.0.1", 0))
            other.bind(("127.0.0.1", 0))
            port = 25565 if console else free.getsockname()[1]
            self.rcon_port = other.getsockname()[1]
        rcon = "" if console else f"enable-rcon=true\nrcon.port={self.rcon_port}\nrcon.password=trial-trial\n"
        (self.folder / "eula.txt").write_text("eula=true\n")
        (self.folder / "server.properties").write_text(f"server-port={port}\n{rcon}{SETTINGS}")
        self.run(console, wait)

    def claim(self):
        """The lock of the folder. The server inherits it, so that it lasts as long as the server
        does, even if this program is killed. The server's own lock lies in the folder we clear."""
        self.folder.parent.mkdir(parents=True, exist_ok=True)
        lock = open(self.folder.with_name(f"{self.folder.name}.lock"), "a+")
        end = time.monotonic() + 5
        while True:
            try:
                fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
                return lock
            except BlockingIOError:
                # One that was just killed takes a moment.
                if time.monotonic() > end:
                    lock.seek(0)
                    sys.exit(f"process {lock.read()} is a server that still runs in {self.folder}: end it first")
            time.sleep(0.05)

    def run(self, console=False, wait=START_SECONDS):
        """Starts the program, again after a stop, with everything as it was left."""
        self.lines = []
        self.news = threading.Condition()
        with self.claim() as lock:
            self.process = subprocess.Popen(
                [server_program()],
                cwd=self.folder,
                stdin=None if console else subprocess.PIPE,
                stdout=None if console else subprocess.PIPE,
                stderr=None if console else subprocess.STDOUT,
                text=True,
                errors="replace",
                pass_fds=[lock.fileno()],
            )
            lock.truncate(0)
            lock.write(str(self.process.pid))
        if not console:
            STARTED.append(self.process)
            threading.Thread(target=self.read, daemon=True).start()
            self.wait_for(r"Done \(", wait)

    def read(self):
        with open(self.folder / "console.log", "w") as log:
            for line in self.process.stdout:
                line = re.sub(r"\x1b\[[0-9;]*m", "", line.rstrip())
                print(line, file=log, flush=True)
                with self.news:
                    self.lines.append(line)
                    self.news.notify_all()

    def wait_for(self, pattern, seconds, start=0):
        """The first line from `start` on that matches."""

        def find():
            return next((l for l in self.lines[start:] if re.search(pattern, l)), None)

        with self.news:
            if self.news.wait_for(find, seconds):
                return find()
        self.process.kill()
        tail = "\n".join(self.lines[-30:])
        sys.exit(f"no line like {pattern!r} within {seconds} s:\n{tail}")

    def ask(self, command, pattern, seconds=10):
        start = len(self.lines)
        self.process.stdin.write(command + "\n")
        self.process.stdin.flush()
        return self.wait_for(pattern, seconds, start)

    def from_afar(self, *commands):
        """What an RCON client reads after each command, and after how many seconds."""
        with socket.create_connection(("127.0.0.1", self.rcon_port), 10) as line, line.makefile("rb") as answers:

            def say(kind, text):
                body = struct.pack("<ii", 1, kind) + text.encode() + b"\0\0"
                line.sendall(struct.pack("<i", len(body)) + body)
                return answers.read(struct.unpack("<i", answers.read(4))[0])[8:-2].decode()

            say(3, "trial-trial")
            for command in commands:
                start = time.monotonic()
                yield say(2, command), time.monotonic() - start

    def stop(self):
        self.process.stdin.write("stop\n")
        self.process.stdin.flush()
        try:
            code = self.process.wait(STOP_SECONDS)
        except subprocess.TimeoutExpired:
            self.process.kill()
            sys.exit(f"the server did not stop within {STOP_SECONDS} s")
        if code:
            sys.exit(f"the server ended with {code}, see {self.folder / 'console.log'}")

    def memory_mb(self, field):
        status = pathlib.Path(f"/proc/{self.process.pid}/status").read_text()
        return int(re.search(rf"{field}:\s+(\d+)", status)[1]) // 1024

    def reset_peak(self):
        pathlib.Path(f"/proc/{self.process.pid}/clear_refs").write_text("5")


def report(*words):
    # In one piece, since both builds are tried at the same time.
    sys.stdout.write(" ".join(str(word) for word in words) + "\n")
    sys.stdout.flush()


def test():
    # Side by side: most of the time is the start of the servers.
    failed = []

    def one(wasm):
        try:
            test_build(wasm)
        except (SystemExit, OSError) as end:
            failed.append(end)
            report("FAILED", "WASM:" if wasm else "native:", end)

    threads = [threading.Thread(target=one, args=(wasm,)) for wasm in ((False,) if WASM_WAITS else (False, True))]
    for thread in threads:
        thread.start()
    for thread in threads:
        thread.join()
    if failed:
        sys.exit(1)


def test_build(wasm):
    build = "WASM" if wasm else "native"
    server = Server(wasm)

    def ask(command, pattern):
        report("ok ", build, server.ask(command, pattern))

    ask("warps", rf"{re.escape(VERSION)} · {build} · Soulshale {re.escape(release())} for Minecraft {GAME}")
    ask("warps", "There are no warps yet")
    # A text of the library, and the marked line.
    ask("delwarp home", "delwarp home ← here")
    # Names of two words, an argument in front of the command, and what follows no name at all.
    ask("editwarp set delay", r"editwarp \[warp\] delay <delay>")
    ask("editwarp home set delay 3s", "editwarp home ← here (set )?delay 3s")
    ask("editwarp fly", "editwarp fly ← here")
    ask("editwarp confirm", "There is nothing to confirm")
    settings = next((server.folder / "plugins").rglob("config.toml"))
    right = settings.read_text()
    settings.write_text(right.replace("most-warps = 100", "most-warps = 0"))
    ask("warps reload", r"config\.toml:\d+: most-warps: Must be a whole number from 1 to 10000")
    settings.write_text(right)
    texts = settings.parent / "lang"
    texts.mkdir()
    changed = {"warps.list.none": "Nothing here, {nobody_knows}.", "warps.common.usage": "Like this: %s", "warps.x": ""}
    (texts / "en_us.json").write_text(json.dumps(changed))
    ask("warps reload", r"lang/en_us\.json: warps\.x: There is no such text")
    # Nobody has a value for it.
    ask("warps", r"Nothing here, \{nobody_knows\}\.")
    ask("delwarp home", "Like this: /delwarp <warp>")
    if not wasm:
        # The second one answers after its handler has returned.
        wanted = ["Nothing here", "warps.x: There is no such text"]
        for (said, seconds), text in zip(server.from_afar("warps", "warps reload"), wanted):
            if text not in said or seconds > 2:
                sys.exit(f"RCON reads {said!r} after {seconds:.1f} s, not {text!r}")
            report("ok ", build, "over RCON:", said.strip().splitlines()[-1])
    if bot := os.environ.get("LOADBOT"):
        at = test_player(server, bot, build)
        saved = json.loads((settings.parent / "warps.json").read_text())
        if list(saved) != ["home"] or any(abs(a - b) > 0.1 for a, b in zip(at, saved["home"]["at"])):
            sys.exit(f"the player is at {at}, but the warps are {saved}")
        report("ok ", build, "saved, and the player is there")
        favourite = json.loads((settings.parent / "players" / f"{ABSENT}.json").read_text())
        if favourite != {"favourite": "home"}:
            sys.exit(f"the file of a player who is not in the game has {favourite}")
        report("ok ", build, "saved for a player who is not in the game")
        test_return(server, bot, build)
    server.stop()
    report("ok ", build, "stopped")


def texts_in(line):
    """The words of a chat line as the bot prints it; nothing for its other lines."""

    def words(part):
        match part:
            case str():
                yield part
            case list():
                for each in part:
                    yield from words(each)
            case dict():
                for key in ("text", "translate", "with", "extra"):
                    yield from words(part.get(key, []))

    return list(words(json.loads(line).get("json", []))) if line.startswith('{"bot"') else []


def start_player(server, bot):
    port = re.search(r"server-port=(\d+)", (server.folder / "server.properties").read_text())[1]
    return subprocess.Popen(
        [bot, "--port", port, "--movement", "still", "--prefix", "Anna", "--log-chat"],
        stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True,
    )  # fmt: skip


def test_return(server, bot, build):
    """The player comes back and is told what the plugin has remembered."""
    server.wait_for(r"Anna\w* lost connection", 30)
    player = start_player(server, bot)
    end = threading.Timer(30, player.kill)
    end.start()
    try:
        player.stdin.write("target 1\n")
        player.stdin.flush()
        hello = "/warp takes you to home."
        if not any(hello in "".join(texts_in(line)) for line in player.stdout):
            sys.exit("the player who is back is not greeted")
        report("ok ", build, hello)
    finally:
        end.cancel()
        player.kill()


def test_player(server, bot, build):
    lines, news = [], threading.Condition()
    player = start_player(server, bot)

    def read():
        for line in player.stdout:
            if line.startswith('{"attacks"'):
                continue
            with news:
                lines.append("".join(texts_in(line)) or line.rstrip())
                news.notify_all()

    def say(text, pattern):
        start = len(lines)
        tell(f"say {text}")
        if text.startswith("!tab"):
            # The bot keeps suggestions until it is asked for them.
            time.sleep(1)
            tell("say !view")
        find = lambda: next((l for l in lines[start:] if re.search(pattern, l)), None)
        with news:
            if not news.wait_for(find, 10):
                sys.exit(f"no answer like {pattern!r} to {text}:\n" + "\n".join(lines[-15:]))
        report("ok ", build, find())

    def tell(text):
        player.stdin.write(text + "\n")
        player.stdin.flush()

    threading.Thread(target=read, daemon=True).start()
    try:
        start = len(server.lines)
        tell("target 1")
        joined = r"(Anna\w*)\[.* logged in with entity"
        name = re.search(joined, server.wait_for(joined, 30, start))[1]
        server.ask(f"op {name}", name)
        say("/setwarp home", "home is a warp now")
        say("!tab /warp h", "suggestions .*home")
        say("!tab /editwarp home s", "suggestions .*set")
        say("/editwarp home set delay 1s", "to home takes 1 s now")
        say("/setwarp away", "away is a warp now")
        say("/delwarp away", "Delete the warp away")
        say("/editwarp confirm", "The warp away is gone")
        # The console asks the player.
        server.ask(f"editwarp home give {name}", "has to agree within")
        start = len(server.lines)
        say("/editwarp confirm", "You have agreed")
        server.wait_for("home belongs to", 10, start)
        server.ask(f"tp {name} 100 100 100", "eleported")
        say(f"/editwarp home favourite {name},{ABSENT}", "takes 2 players to home now")
        say("/warp", "on your way to home")
        # Until the warps are saved.
        time.sleep(2)
        at = server.ask(f"data get entity {name} Pos", r"entity data: \[")
        return [float(n) for n in re.findall(r"(-?[\d.]+)d", at.split("data: ")[1])]
    finally:
        player.kill()


def measure(wasm, commands):
    server = Server(wasm)
    for command in commands:
        server.reset_peak()
        before = server.memory_mb("VmRSS")
        start = len(server.lines)
        server.process.stdin.write(command + "\n")
        server.process.stdin.flush()
        # `tick query` covers the last 100 ticks, so they shall all be ticks after the command.
        time.sleep(5.5)
        for line in server.lines[start:]:
            print("   ", line)
        ticks = server.ask("tick query", r"[Pp]ercentiles")
        print(f"{command}: {ticks.split(': ', 1)[1]}")
        print(f"{command}: peak memory {server.memory_mb('VmHWM')} MiB, {before} MiB before", flush=True)
    server.stop()


def main():
    match sys.argv[1:]:
        case ["run" | "test" | "measure" as mode, *rest]:
            wasm = "--wasm" in rest
            commands = [a for a in rest if a != "--wasm"]
        case _:
            sys.exit(__doc__)
    if not os.environ.get("SKIP_BUILD"):
        only = [] if mode == "test" else ["--wasm" if wasm else "--native"]
        subprocess.run([ROOT / "scripts/package.sh", *only], check=True)
    if mode == "run":
        Server(wasm, console=True).process.wait()
    elif mode == "test":
        test()
    else:
        measure(wasm, commands)


if __name__ == "__main__":
    main()
