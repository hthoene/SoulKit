#!/usr/bin/env python3
"""The interface for other plugins (docs/architecture.md, section 13) between real plugins on real
servers: Warps, which offers something, and Tour, which uses it, each as native and as WASM build,
and a plugin in Java.

usage: interface.py [native-native | wasm-native | native-wasm | wasm-wasm]...

The first word is the build of Warps, the second that of Tour. All of them run side by side if none
is named. Builds the packages first; SKIP_BUILD=1 uses those in dist/. By starting the servers you
accept Minecraft's EULA (https://aka.ms/MinecraftEULA).

Until there are releases with everything it needs, the environment names what to use:

  SOULSHALE    the program of the server; without it the release `server.py` names
  WASM_LAYER   the folder `wasm` of a built WebAssembly layer
  OPENBUKKIT   the folder `build/dist` of a built Open Bukkit Layer; without it there is no Java
  JAVA_HOME    a JDK the Open Bukkit Layer runs on

`cost` tells what a call takes, as an upper bound: look at the load beside it.
"""

import hashlib
import json
import os
import pathlib
import re
import shutil
import subprocess
import sys
import threading
import urllib.request
import zipfile

from project import ROOT, TARGET
from server import CACHE, Server, report

PAIRS = ["native-native", "wasm-native", "native-wasm", "wasm-wasm"]
JAVA_SOURCES = ROOT / "examples/tour/java"
# What the plugin in Java is compiled against, out of the list the layer brings along.
NEEDED = re.compile(r"io\.papermc\.paper:paper-api|net\.kyori:")
JARS = "https://repo.papermc.io/repository/maven-public"
ORDER_OVER = re.compile(r"the end of (\S+): (.*)")


def java_libraries(layer):
    """The interfaces the layer has, downloaded once and checked."""
    with zipfile.ZipFile(layer / "plugins/openbukkit/openbukkit.jar") as package:
        listed = package.read("libraries.txt").decode().splitlines()
    CACHE.mkdir(parents=True, exist_ok=True)
    for group, name, version, sha256 in (re.split("[: ]", l)[:4] for l in listed if NEEDED.match(l)):
        file = CACHE / f"{name}-{version}.jar"
        if not file.exists():
            url = f"{JARS}/{group.replace('.', '/')}/{name}/{version}/{file.name}"
            with urllib.request.urlopen(url) as answer:
                content = answer.read()
            if hashlib.sha256(content).hexdigest() != sha256:
                sys.exit(f"{url}: another SHA-256 than expected")
            file.write_bytes(content)
        yield str(file)


def java_plugin(layer):
    """Compiles the plugin in Java, with the library of the layer in its jar."""
    library = next(layer.glob("openbukkit-plugin-apis-*.jar"))
    path = os.pathsep.join([str(library), *java_libraries(layer)])
    out = TARGET / "java"
    shutil.rmtree(out, ignore_errors=True)
    out.mkdir(parents=True)
    javac = pathlib.Path(os.environ["JAVA_HOME"]) / "bin/javac"
    subprocess.run(
        [javac, "--release", "21", "-nowarn", "-proc:none", "-cp", path, "-d", out,
         JAVA_SOURCES / "WarpsVisitor.java"], check=True,
    )  # fmt: skip
    jar = TARGET / "WarpsVisitor.jar"
    with zipfile.ZipFile(jar, "w") as package, zipfile.ZipFile(library) as shared:
        package.write(JAVA_SOURCES / "plugin.yml", "plugin.yml")
        for file in out.rglob("*.class"):
            package.write(file, file.relative_to(out))
        for name in shared.namelist():
            if name.endswith(".class"):
                package.writestr(name, shared.read(name))
    return jar


class Trial(Server):
    """A server with both plugins, and what has gone wrong on it."""

    def __init__(self, pair, visitor):
        self.pair, self.failed, self.told, self.waits = pair, [], [], set()
        self.warps_wasm, self.tour_wasm = (build == "wasm" for build in pair.split("-"))
        files = {"plugins": [], "plugins/wasm": []}
        for name, wasm in (("warps", self.warps_wasm), ("tour", self.tour_wasm)):
            package = ROOT / "dist" / f"{name}.{'wasm' if wasm else 'soul'}"
            files["plugins/wasm" if wasm else "plugins"].append(package)
        if self.warps_wasm or self.tour_wasm:
            layer = pathlib.Path(os.environ["WASM_LAYER"])
            files["plugins/wasm"] += list(layer.iterdir())
        else:
            del files["plugins/wasm"]
        self.has_java = bool(visitor) and pair == "native-native"
        if self.has_java:
            files["plugins"] += [pathlib.Path(os.environ["OPENBUKKIT"]) / "plugins/openbukkit", visitor]
        self.start(f"interface-{pair}", files)

    def expect(self, what, pattern, start, seconds=10):
        """Goes on after a miss, so that one run shows all of them."""

        def find():
            return next((l for l in self.lines[start:] if re.search(pattern, l)), None)

        with self.news:
            line = self.news.wait_for(find, seconds) and find()
        if line:
            report("ok ", f"{self.pair}: {what}:", re.sub(r"^.*?(INFO|WARN|ERROR)\S*\s*", "", line))
        else:
            tail = "\n     ".join(self.lines[start:][-8:])
            self.failed.append(what)
            report("FAILED", f"{self.pair}: {what}: no line like {pattern!r} in\n     {tail}")
        return line

    def say(self, command):
        start = len(self.lines)
        self.process.stdin.write(command + "\n")
        self.process.stdin.flush()
        return start

    def try_it(self, what, command, *patterns, seconds=10):
        start = self.say(command)
        for pattern in patterns:
            self.expect(what, pattern, start, seconds)
        return start

    def turn(self, plugin, on):
        """Turns a plugin off or on and answers where the lines about it begin."""
        start = self.say(f"soulshale plugins {'enable' if on else 'disable'} {plugin}")
        self.expect(f"{plugin} is {'on' if on else 'off'}", rf"(?i){plugin}.* (is )?(turned )?{'on|enabled' if on else 'off|disabled'}", start, 20)
        return start

    def finds(self, what, start):
        """Warps finds what Tour adds when it is switched on after Tour."""
        adds = "tour adds 1 kinds of places"
        early = self.expect(what, f"{adds}|tour adds .*WrongPhase", start, 20)
        if early and "WrongPhase" in early:
            # Until the WebAssembly layer lets a plugin call others in its `enable`.
            self.waits.add("a WASM build asks for extensions in its `enable`")
            self.try_it("found by hand", "warps reload", adds)

    def order(self, name, seconds):
        self.told.append(name)
        return self.try_it(f"an order for {seconds} s", f"tour open {name} {seconds}", "tour Open: taken")

    def ends(self, name, end, start, seconds=10):
        self.expect("its end", rf"the end of {name}: {end}", start, seconds)

    def settings(self, *changes):
        """Changes settings of Warps and has it read them."""
        file = next((self.folder / "plugins").rglob("warps/config.toml"))
        text = file.read_text()
        for old, new in changes:
            if old not in text:
                sys.exit(f"{file} has no line {old}")
            text = text.replace(old, new)
        file.write_text(text)
        return self.try_it("settings are read again", "warps reload", "up to date|Settings")


def trial(server):
    try_it, expect = server.try_it, server.expect
    adds = "tour adds 1 kinds of places"
    expect("the extension is found at the start", adds, 0, 20)
    try_it("what it adds", "warps kinds", r"Arena \(tour\)")
    try_it("an open function", "tour near", r"tour Near: 0 warps near \[\]")
    if server.tour_wasm:
        try_it("without the grant", "tour set stage", "tour Set: .*(?i:denied|grant)")
        try_it("the grant", "wasm grant tour plugins.call.warps", "tour may call every function of warps")
        if server.warps_wasm:
            # A WASM plugin needs one for any plugin that may do more than itself, even to ask what
            # it adds.
            try_it("a grant back", "wasm grant warps plugins.call.tour", "warps may call every")
    try_it("a change", "tour set stage", "tour Set: it is there")
    try_it("which is there at once", "tour near", r"1 warps near \[stage\]")

    # Orders. Tour asks Warps while it hears that Warps makes one.
    start = server.order("later", 1)
    # A sandbox lets nobody in twice.
    near = "warps: the plugin is running already" if server.warps_wasm else r"1 warps near \[stage\]"
    expect("a question while Warps is in a call", f"tour makes the warp later, {near}", start)
    server.ends("later", "done", start)
    try_it("the end is known", "tour state", "tour State: done")
    start = server.order("atonce", 0)
    server.ends("atonce", "done", start)
    start = server.order("secret", 1)
    server.ends("secret", "failed, another plugin does not want", start)
    start = server.order("twice", 1)
    try_it("the same id while it waits", "tour again", "tour Again: failed: .*waiting for its end already")
    server.ends("twice", "done", start)
    start = try_it("the same id when it is over", "tour again", "tour Again: taken")
    server.told.append("twice")
    server.ends("twice", "done", start)

    # Either one is switched off and on, also with an open order.
    start = server.order("long", 60)
    server.turn("warps", False)
    server.ends("long", "stopped", start)
    try_it("without Warps", "tour near", "tour Near: no Warps: ")
    server.finds("it is found again", server.turn("warps", True))
    try_it("with Warps again", "tour near", r"warps near \[.*stage")
    orphan = server.say("tour open orphan 2")
    expect("what is gone adds nothing", "tour adds nothing any more", server.turn("tour", False))
    try_it("nothing is added", "warps kinds", "No plugin has added|Shop")
    expect("it is found when it comes back", adds, server.turn("tour", True), 20)
    expect("an order whose giver has gone", "tour makes the warp orphan", orphan)
    try_it("the order went on without it", "tour near", "near .*orphan")
    server.turn("warps", False)
    server.turn("tour", False)
    server.turn("tour", True)
    server.finds("Tour first", server.turn("warps", True))
    server.turn("warps", False)
    server.turn("tour", False)
    server.turn("warps", True)
    expect("Warps first", adds, server.turn("tour", True), 20)

    # What the operator says.
    start = server.settings(("denied-plugins = []", 'denied-plugins = ["tour"]'))
    expect("shut out", "tour adds nothing any more", start)
    try_it("a plugin that is shut out", "tour set no", "Warps refuses, off: ")
    start = server.settings(('denied-plugins = ["tour"]', "denied-plugins = []"))
    expect("no longer shut out", adds, start)
    start = server.settings(("[api]", "[api]"), ("\nenabled = true", "\nenabled = false"))
    expect("switched off", "tour adds nothing any more", start)
    try_it("a plugin that offers nothing", "tour near", "Warps refuses, off: ")
    start = server.settings(
        ("\nenabled = false", "\nenabled = true"),
        ("max-open-orders = 64", "max-open-orders = 1"),
        ("log-changes = false", "log-changes = true"),
    )
    expect("switched on", adds, start)
    try_it("a change in the log", "tour set stage", "the plugin tour has called warp.set .*stage")
    start = server.order("only", 2)
    try_it("one order too many", "tour open more 1", "Warps refuses, limit: ")
    server.ends("only", "done", start)
    if server.has_java:
        java(server)

    # In the sandbox 50 ms are the end of a call.
    calls = 200 if server.tour_wasm else 20_000
    try_it("cost", f"tour cost small {calls}", "tour Cost: .* µs a call", seconds=60)
    try_it("cost with 8 KiB more", f"tour cost wide {calls}", "tour Cost: .* µs a call", seconds=60)
    report("   ", f"{server.pair}: load {os.getloadavg()[0]:.0f} on {os.cpu_count()} processors")

    # The other order of starting, and nothing said twice.
    ends = [m[1] for m in map(ORDER_OVER.search, server.lines) if m and "visit" not in m.string]
    if sorted(ends) != sorted(server.told):
        server.failed.append("each end once")
        report("FAILED", f"{server.pair}: the ends are {sorted(ends)}, not {sorted(server.told)}")
    server.stop()
    if not server.warps_wasm and not server.tour_wasm:
        for first, second in (("warps", "tour"), ("tour", "warps")):
            starts_first(server, first, second)
            server.run()
            expect(f"{first} is loaded first", adds, 0, 20)
            # Whoever is loaded last stops first, and hears nothing any more.
            start = server.order("restart", 60)
            server.stop()
            if first == "tour":
                server.ends("restart", "stopped", start)
    problems = [l for l in server.lines if re.search(r"panick|crashed", l)]
    if problems:
        server.failed.append("no crash")
        report("FAILED", f"{server.pair}:", *problems)


def starts_first(server, first, second):
    """Says in the packages which plugin is loaded before the other one."""
    for plugin, others in ((first, "[]"), (second, f'["{first}"]')):
        package = server.folder / "plugins" / f"{plugin}.soul"
        with zipfile.ZipFile(ROOT / "dist" / package.name) as old:
            entries = {name: old.read(name) for name in old.namelist()}
        entries["plugin.toml"] += f"\nsoft-depends = {others}\n".encode()
        with zipfile.ZipFile(package, "w") as new:
            for name, content in entries.items():
                new.writestr(name, content)


def java(server):
    try_it, expect = server.try_it, server.expect
    adds = "warpsvisitor adds 2 kinds of places"
    expect("an extension in Java", adds, 0)
    try_it("what Java adds", "warps kinds", r"Shop \(warpsvisitor\)")
    try_it("Java calls", "visit near", r"visit near: \{names=\[.*stage")
    start = try_it("Java changes", "visit set shop", r"visit set: \{\}")
    expect("others hear of it", "warpsvisitor makes the warp shop, ", start)
    start = try_it("Java orders", "visit open kiosk 1", r"visit open: \{\}")
    expect("Java hears the end", r"visit the end of 4: \{.*end=done", start)
    try_it("a field nobody knows", "visit wrong x", "visit wrong: .*the field colour")
    expect("without Java", "warpsvisitor adds nothing any more", server.turn("WarpsVisitor", False))
    expect("with Java again", adds, server.turn("WarpsVisitor", True), 20)


def main():
    pairs = sys.argv[1:] or PAIRS
    if unknown := set(pairs) - set(PAIRS):
        sys.exit(f"{', '.join(unknown)}?\n{__doc__}")
    if not os.environ.get("WASM_LAYER"):
        report("without WASM_LAYER only native plugins are tried")
        pairs = [pair for pair in pairs if "wasm" not in pair]
    if not os.environ.get("SKIP_BUILD"):
        for plugin in ("examples/warps", "examples/tour"):
            subprocess.run([ROOT / "scripts/package.sh"], check=True, env=os.environ | {"PLUGIN": plugin})
    layer = os.environ.get("OPENBUKKIT")
    visitor = java_plugin(pathlib.Path(layer)) if layer else None
    if not visitor:
        report("without OPENBUKKIT there is no plugin in Java")
    failed = {}

    def one(pair):
        try:
            server = Trial(pair, visitor)
            failed[pair] = ["it did not come to its end"]
            trial(server)
            failed[pair] = server.failed
            for gap in server.waits:
                report("WAITS ", f"{pair}: for Soulshale: {gap}")
        except SystemExit as end:
            failed[pair] = [str(end)]

    threads = [threading.Thread(target=one, args=(pair,)) for pair in pairs]
    for thread in threads:
        thread.start()
    for thread in threads:
        thread.join()
    for pair in pairs:
        report(f"{pair}:", "; ".join(failed[pair]) or "everything works")
    if any(failed.values()):
        sys.exit(1)


if __name__ == "__main__":
    main()
