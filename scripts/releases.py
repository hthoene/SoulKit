#!/usr/bin/env python3
"""Releases of all plugins and of this library: what is due, and everything until it is on GitHub.

usage: releases.py [--dry-run] <command>

  due                             what has changed for users since the last release of each repository,
                                  and what stands in the way of the next one
  prepare [<repository>=<version>]...
                                  a branch for each one with changes: version, date, documents, and the same
                                  library for all. One whose library alone is newer gets that and no release.
                                  Then hand the branches over for landing
  fix <repository> [<commit>]...  instead of `prepare`, an important fix alone: these commits of main on top of
                                  the last release, on the branch release-<version>. Without commits that branch
                                  as somebody has made it
  build | test | publish          each with what comes before it: waits until the branches are on main, builds
                                  the packages, runs every test with exactly these packages and then all plugins
                                  on one server, publishes what is green and looks at what arrived on GitHub
  crates                          only the last step of `publish`: the crates of the newest released library on
                                  crates.io, as far as they are not there. What is there stays for ever

Interrupted, or after a red test, the same command goes on where it stopped: what is built or green for
the same content is not done again, and what is published never. A red repository stays back and the others
come out, unless all of them together fail. If its main has gone on since, the newest commit is tried.

--dry-run changes nothing others can see: branches stay here, builds take the commits from here, and
`publish` says what it would do. PROFILE=trial builds much faster, to try all this out, and is never published.

It needs what the scripts of the repositories need, gh with a login, and a JDK 25 in JAVA_HOME. The
repositories and their tests stand in scripts/releasing/family.toml, everything else in the folder FAMILY
names, or .scratch/family beside this repository. At the end of each call, green or red, the clones there and
what was compiled go; packages, logs, result.txt and the compiler cache stay. `build`, `test` and `publish` begin only with 40 GB free.
"""

import os
import signal
import sys
import time
from concurrent.futures import ThreadPoolExecutor

from releasing import changes, publish
from releasing.family import FOLDER, Problem, State, aside, family, tidy
from releasing.work import Work, enough_room, java


def minutes(seconds):
    return f"{seconds} s" if seconds < 100 else f"{round(seconds / 60)} min"


def result(work, together):
    """The short result, for whoever only reads this."""
    lines = []
    for name, entry in work.state["run"].items():
        if entry.get("published"):
            what = f"published {entry['published']}, {work.repositories[name].url}/releases/tag/v{entry['version']}"
            if then := work.repositories[name].config.get("then"):
                what += f"\n    still to do: {then.replace('{version}', entry['version'])}"
        elif entry.get("why"):
            what = f"STAYS BACK: {entry['why']}"
        else:
            what = entry.get("said") or ("green" if entry.get("green") else "built")
        lines.append(f"{name} {entry['version']} ({entry['commit'][:9]}): {what}")
    if together is False:
        lines.append(f"NOTHING COMES OUT: {work.trouble or 'the plugins fail together on one server'}")
    done = {(s["repository"], s["name"], s["when"]): s for s in work.steps}.values()
    for step in done:
        if not step["ok"]:
            lines += ["", f"FAILED  {step['repository']}: {step['name']}, {step['log']}", *(f"    {line}" for line in work.why(step))]
        elif warned := [line for line in work.said(step) if line.startswith("warning: see ")]:
            lines.append(f"look at  {step['log']}: {warned[0]}")
    lines += ["", "Time of the steps:"]
    for name in work.repositories:
        own = [f"{s['name']} {minutes(s['seconds'])}" for s in done if s["repository"] == name]
        if own:
            lines.append(f"  {name}: {', '.join(own)}")
    lines.append(f"  all: {minutes(sum(step['seconds'] for step in done))}")
    return lines


def main():
    words = [word for word in sys.argv[1:] if word != "--dry-run"]
    dry = "--dry-run" in sys.argv[1:]
    if not words or words[0] not in ("due", "prepare", "fix", "build", "test", "publish", "crates"):
        sys.exit(__doc__)
    command, *rest = words
    # So that what runs is ended with it.
    signal.signal(signal.SIGTERM, lambda *_: sys.exit(143))
    state, repositories = State(), family()
    if command in ("build", "test", "publish"):
        enough_room()
    try:
        act(command, rest, dry, state, repositories)
    finally:
        tidy(state, repositories, dry)


def act(command, rest, dry, state, repositories):
    with ThreadPoolExecutor() as side_by_side:
        list(side_by_side.map(lambda repository: repository.fetch(), repositories.values()))
    env = aside(repositories) if dry else {}
    together = None
    if command == "due":
        lines = changes.due(state, repositories)
    elif command == "prepare":
        versions = dict(word.split("=", 1) for word in rest if "=" in word)
        if len(versions) != len(rest) or set(versions) - set(repositories):
            sys.exit(__doc__)
        lines = changes.prepare(state, repositories, versions, os.environ | env, dry)
    elif command == "fix":
        if not rest or rest[0] not in repositories or not repositories[rest[0]].versions():
            sys.exit(__doc__)
        lines = changes.fix(state, repositories[rest[0]], rest[1:], os.environ | env, dry)
    else:
        work = Work(state, repositories, dry, env)
        if command == "crates":
            library = next(r for r in repositories.values() if r.is_library)
            lines = [publish.crates(work, library, dry)]
        else:
            lines, together = release(work, command)
    text = "\n".join(lines)
    print(f"\n{text}")
    (FOLDER / "result.txt").write_text(f"{time.strftime('%Y-%m-%d %H:%M')} {' '.join(sys.argv[1:])}\n\n{text}\n")
    if together is False or any(entry.get("why") for entry in state["run"].values()):
        sys.exit(1)


def release(work, command):
    entries = work.state["run"]
    if not entries:
        return ["nothing is prepared"], None
    if not work.dry and work.profile != "release" and command == "publish":
        raise Problem(f"PROFILE={work.profile} is no release")
    java()
    work.land()
    if command == "build":
        with work.own_cache():
            work.build_all()
        return result(work, None), None
    together = work.test_all()
    if command == "publish" and together:
        for name, repository in work.repositories.items():
            if (entry := entries.get(name)) and entry.get("green") and not entry.get("published"):
                if repository.is_held:
                    entry["said"] = "green, but HELD BACK by `held` in family.toml"
                    continue
                try:
                    # The library has to have arrived by now.
                    work.is_free(repository, entry, work.coming() if work.dry else {})
                    entry["said"] = publish.publish(work, repository, entry)
                except Problem as problem:
                    entry["why"] = str(problem)
                work.state.save()
        said = result(work, together)
        library = next(r for r in work.repositories.values() if r.is_library)
        if not work.dry and library.config.get("crates"):
            # Last, so that nothing on GitHub waits for it.
            try:
                said.append(publish.crates(work, library, False))
            except Problem as problem:
                said.append(f"crates.io: {problem}")
                together = False
        if work.dry and all(entry.get("green") for entry in entries.values()):
            # A dry run ends here, and its commits with it.
            entries.clear()
        return said, together
    return result(work, together), together


if __name__ == "__main__":
    try:
        main()
    except Problem as problem:
        sys.exit(f"stopped: {problem}")
