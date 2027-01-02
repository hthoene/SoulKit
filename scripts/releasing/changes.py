"""What a release brings and what stands in its way, and the branches that prepare it."""

import ast
import datetime
import re

from .family import OWNER, SOULSHALE, Problem, github, number, run

HEADING = re.compile(r"^## (Unreleased|\d+\.\d+\.\d+)(?: \((\d{4}-\d\d-\d\d)\))?[ \t]*$", re.MULTILINE)
# What people get of a plugin. The rest is for tests.
CODE = ["crates", "package", "lang", "src", ":!*/tests/*", ":!*/tests.rs", ":!*testing*", ":!*/examples/*", ":!*/benches/*"]
CONVENTIONS = "docs/CONVENTIONS.md"


def sections(changelog):
    """The versions of a CHANGELOG.md, the newest first: version, date and text."""
    found = list(HEADING.finditer(changelog))
    ends = [heading.start() for heading in found[1:]] + [len(changelog)]
    return [(h[1], h[2], changelog[h.end() : end].strip()) for h, end in zip(found, ends)]


def news(repository, commit):
    """The section that is not released yet, or None."""
    top = next(iter(sections(repository.read(commit, "CHANGELOG.md"))), None)
    return top if top and top[0] not in repository.versions() and top[2] else None


def brings_only_fixes(text):
    """Whether every entry is a fix, or a note on updating and on what is still missing."""
    under = ""
    for line in text.splitlines():
        if line.startswith("### "):
            under = line[4:].lower()
        elif line.startswith("- ") and not under.startswith(("fixed", "before you update", "known limit")):
            if not re.match(r"- (\*\*)?(Fixed|To update)\b", line):
                return False
    return True


def next_version(last, text):
    """Fixes raise the last number, everything else the middle one."""
    if last is None:
        return "0.1.0"
    first, middle, end = number(last)
    return f"{first}.{middle}.{end + 1}" if brings_only_fixes(text) else f"{first}.{middle + 1}.0"


def code_commits(repository, commit):
    """The commits since the last release that change what people get, each with whether it has a line
    in the changelog."""
    versions = repository.versions()
    since = [f"v{versions[0]}...{commit}"] if versions else [commit]
    log = ["log", "--no-merges", "--cherry-pick", "--right-only", "--format=%h %s", *since, "--"]
    told = set(repository.git(*log, "CHANGELOG.md").splitlines())
    return [(line, line in told) for line in repository.git(*log, *CODE).splitlines()]


def released_soulshale(state, address, commit):
    """Whether a released Soulshale, or layer of it, has this commit."""
    key = f"{address} {commit}"
    if not state["released"].get(key):
        slug = address.removeprefix("https://github.com/")
        tags = [r["tag_name"] for r in github(f"repos/{slug}/releases?per_page=60") or [] if not r["draft"]]
        tag = next((tag for tag in tags if re.match(r"v\d", tag)), None)
        answer = tag and github(f"repos/{slug}/compare/{commit}...{tag.replace('+', '%2B')}?per_page=1")
        if not answer or answer["status"] not in ("ahead", "identical"):
            return False
        state["released"][key] = True
        state.save()
    return True


def obstacles(state, repositories, repository, commit, coming=()):
    """What stands in the way of a release of this commit. `coming` are the libraries that come out
    with it, by name and commit."""
    found, coming = [], dict(coming)
    libraries = {r.url: r for r in repositories.values() if r.is_library}
    for address, commits in repository.pins(commit).items():
        for pin in commits:
            if library := libraries.get(address):
                tags = [f"v{v}" for v in library.versions()] + [c for n, c in coming.items() if n == library.name]
                if not any(library.contains(tag, pin) for tag in tags):
                    found.append(f"names {library.name} {pin[:9]}, which is not released")
            elif address.startswith(SOULSHALE) and not released_soulshale(state, address, pin):
                found.append(f"names {address.rsplit('/', 1)[1]} {pin[:9]}, which is not released")
    if red := [step["name"] for step in list(state["steps"].values()) if step["commit"] == commit and not step["ok"]]:
        found.append(f"{', '.join(red)} failed on {commit[:9]}")
    return found


def due(state, repositories):
    """What `due` says, one line and more for each repository."""
    lines = []
    for repository in repositories.values():
        if not repository.is_released:
            continue
        main = repository.commit("origin/main")
        versions, top, commits = repository.versions(), news(repository, main), code_commits(repository, main)
        last = f"v{versions[0]}" if versions else "never released"
        if top:
            entries = len(re.findall(r"^- ", top[2], re.MULTILINE))
            what = f"{top[0]}{f' of {top[1]}' if top[1] else ''} is due, {entries} entries"
            if bare := [line for line, told in commits if not told]:
                what += f"; {len(bare)} of {len(commits)} commits to the code have no line of their own"
        else:
            what = "nothing for users"
        lines.append(f"{repository.name:<11} {last}, main {main[:9]}: {what}")
        if repository.is_held:
            lines.append(f"{'':<11} ! `held` in family.toml: it is tested, but does not come out")
        if top and versions and top[0] != "Unreleased" and number(top[0]) < number(next_version(versions[0], top[2])):
            lines.append(f"{'':<11} ! {top[0]} is a number for fixes only, but it brings more")
        if not top and commits:
            lines.append(f"{'':<11} ! {len(commits)} commits change the code, and CHANGELOG.md has no line:")
            lines += [f"{'':<13} {line}" for line, _ in commits[:8]]
        lines += [f"{'':<11} ! {what}" for what in obstacles(state, repositories, repository, main)]
    return lines


def edit(repository, path, change):
    file = repository.folder / path
    before = file.read_text()
    if (after := change(before)) != before:
        file.write_text(after)


def raise_version(repository, old, new, library=None):
    """The version in the manifests, and where the documents name it."""
    today = datetime.date.today().isoformat()

    def manifest(text):
        return text.replace(f'version = "{old}"', f'version = "{new}"', 1).replace(f'version = "={old}"', f'version = "={new}"')

    def document(text):
        text = text.replace(f'tag = "v{old}"', f'tag = "v{new}"')
        lines = text.split("\n")
        for at, line in enumerate(lines):
            # Where it names no version it tells of something else, on its own date.
            if line.startswith("State: ") and f"version {old}" in line:
                line = re.sub(r"(?<=State: )\d{4}-\d\d-\d\d", today, line)
                line = line.replace(f"version {old}", f"version {new}")
                lines[at] = re.sub(rf"\b{library[0]} \d+\.\d+\.\d+", " ".join(library), line) if library else line
        return "\n".join(lines)

    # As a plugin names the library from crates.io, without the last number.
    named = re.compile(rf'^({repository.name.lower()}[\w-]* = (?:{{ version = )?"){re.escape(old.rpartition(".")[0])}"', re.MULTILINE)

    def from_crates_io(text):
        return named.sub(rf'\g<1>{new.rpartition(".")[0]}"', text)

    edit(repository, "Cargo.toml", manifest)
    for path in repository.git("ls-files", "*.md").splitlines():
        if path != "CHANGELOG.md":
            edit(repository, path, document)
    if repository.is_library:
        for path in repository.git("ls-files", "README.md", "docs/*.md", "examples/*/Cargo.toml").splitlines():
            edit(repository, path, from_crates_io)


def date_changes(repository, version):
    today = datetime.date.today().isoformat()
    edit(repository, "CHANGELOG.md", lambda text: HEADING.sub(f"## {version} ({today})", text, count=1))


def raise_pins(repository, pins):
    """Names other commits of the family, and takes over the files that are the same everywhere."""
    for other, commit in pins.items():
        name = re.compile(rf'({re.escape(OWNER)}/{other.name}(?:\.git)?", rev = ")\w+')
        edit(repository, "Cargo.toml", lambda text: name.sub(rf"\g<1>{commit}", text))
        if not other.is_library:
            continue
        listed = re.search(r"^SHARED = (\[.*?^\])", other.read(commit, "scripts/lint.py"), re.MULTILINE | re.DOTALL)
        for path in ast.literal_eval(listed[1]):
            edit(repository, path, lambda _: other.read(commit, path))
        parts = re.compile(r"(?<=\n)# Part 1.*?(?=\n# Part 2)", re.DOTALL)
        shared = parts.search(other.read(commit, CONVENTIONS))[0]
        edit(repository, CONVENTIONS, lambda text: parts.sub(lambda _: shared, text))


def differs(library, old, new):
    """Whether a plugin gets anything else from the newer commit."""
    return bool(library.git("diff", "--name-only", old, new, "--", "crates", "Cargo.toml", "Cargo.lock", "scripts", CONVENTIONS))


def commit_all(repository, branch, message, env, dry):
    """Commits everything on a branch and pushes it; the same as before is not made twice."""
    run("cargo", "update", "--workspace", cwd=repository.folder, env=env)
    repository.git("commit", "--quiet", "--all", "--message", message)
    made = repository.commit("HEAD")
    there = f"refs/remotes/origin/{branch}"
    if not dry and repository.git("for-each-ref", there):
        same = repository.git("rev-parse", f"{there}^{{tree}}", f"{made}^{{tree}}", f"{there}^", f"{made}^").split()
        if same[0] == same[1] and same[2] == same[3]:
            return repository.commit(there)
    repository.git("branch", "--force", branch, made)
    if not dry:
        repository.git("push", "--quiet", "--force", "origin", branch)
    return made


def other_soulshale(repository, commit, other, target):
    """The commits of Soulshale this repository is built for, if the other one is built for a different one."""
    own, theirs = repository.pins(commit).get(SOULSHALE), other.pins(target).get(SOULSHALE)
    return own if own and theirs and own != theirs else None


def released_with(library, pins):
    """The first released version of the library that has all these commits."""
    return next((v for v in reversed(library.versions()) if all(library.contains(f"v{v}", pin) for pin in pins)), None)


def prepare(state, repositories, versions, env, dry):
    """The branches of a release from main. Returns what to say of each repository."""
    said, made, coming, raised = [], {}, {}, {}
    state["run"].clear()
    for repository in repositories.values():
        main = repository.commit("origin/main")
        top = news(repository, main) if repository.is_released else None
        pins = {}
        for other in repositories.values():
            named = repository.pins(main).get(other.url, set())
            if not named or repository.is_library:
                continue
            target = made.get(other.name)
            if other.is_library and not target and other.versions():
                target = other.commit(f"v{other.versions()[0]}")
                target = target if all(other.contains(target, pin) for pin in named) else None
            # Another plugin is raised only along with the library, which both have to name alike.
            if target and (any(differs(other, pin, target) for pin in named) if other.is_library else pins):
                pins[other] = target
        library = next((other for other in pins if other.is_library), None)
        # A library for a newer Soulshale would make the plugin need that server, too. So it stays with the
        # released one it names until its main names the newer Soulshale.
        kept = None
        if library and (own := other_soulshale(repository, main, library, pins[library])):
            if version := released_with(library, repository.pins(main)[library.url]):
                kept = f"keeps {library.name} {version}, for Soulshale {' and '.join(c[:9] for c in sorted(own))}"
                pins, library = {}, None
        if not top and not pins:
            if kept:
                said.append(f"{repository.name}: {kept}, no release")
            continue
        blocked = obstacles(state, repositories, repository, main, coming | {o.name: main for o in pins if o.is_library})
        blocked = [b for b in blocked if not (library and f"names {library.name} " in b) and " failed on " not in b]
        for other, commit in pins.items():
            # Two versions of the interface in one plugin do not build.
            if other.is_library and other_soulshale(repository, main, other, commit):
                blocked.append(f"names another commit of Soulshale than {other.name} {other.version(commit)}")
        if blocked:
            said.append(f"{repository.name}: not prepared, it {'; '.join(blocked)}")
            continue
        old, last = repository.version(main), (repository.versions() or [None])[0]
        repository.checkout(main)
        words = []
        if top:
            version = versions.get(repository.name) or (next_version(last, top[2]) if top[0] == "Unreleased" else top[0])
            if last and number(version) <= number(last):
                raise Problem(f"{repository.name}: {version} is not above {last}")
            if top[0] != version or not top[1] or old != version or pins:
                date_changes(repository, version)
                named = library and [library.name, library.version(pins[library])]
                raise_version(repository, old, version, named)
                words.append("Dates its changes.")
        if pins:
            raise_pins(repository, pins)
            words.append(f"Names {' and '.join(f'{o.name} {c[:9]}' for o, c in pins.items())}.")
        branch = commit = None
        if words:
            branch = f"version-{version}" if top else f"{library.name.lower()}-{library.version(pins[library])}"
            title = f"Version {version}" if top else f"Build with {library.name} {library.version(pins[library])}"
            commit = commit_all(repository, branch, f"{title}\n\n{' '.join(words)}", env, dry)
            made[repository.name] = commit
        elif repository.is_library:
            made[repository.name] = main
        if top:
            state["run"][repository.name] = {"version": version, "from": "main", "prepared": commit or main}
            coming[repository.name] = commit or main
        what = f"{version}, last {last or 'none'}" if top else "only the pin, no release"
        said.append(f"{repository.name}: {what}" + (f"; branch {branch} ({commit[:9]})" if branch else "; main is ready") + (f"; {kept}" if kept else ""))
    if not state["run"]:
        said.append("nothing to release")
    state.save()
    return said


def added_lines(repository, commit):
    """What a commit adds to the changelog."""
    diff = repository.git("show", "--format=", "--unified=0", commit, "--", "CHANGELOG.md").splitlines()
    return [line[1:] for line in diff if line.startswith("+") and not line.startswith(("+++", "+## "))]


def fix(state, repository, commits, env, dry):
    """A release with these commits of main and nothing else, on a branch off the last released state.
    Without commits the branch is taken as it is, for a fix made by hand."""
    last = repository.versions()[0]
    first, middle, end = number(last)
    version = f"{first}.{middle}.{end + 1}"
    branch, main = f"release-{version}", repository.commit("origin/main")
    said = []
    if commits:
        commits = [repository.commit(name) for name in commits]
        repository.checkout(f"v{last}")
        lines = []
        for commit in commits:
            if not repository.contains(main, commit):
                said.append(f"{commit[:9]} is not on main: it has to land there too")
            lines += added_lines(repository, commit)
            before = repository.git("status", "--porcelain")
            fits = run_quietly(repository, "cherry-pick", "--no-commit", commit)
            changed = repository.git("status", "--porcelain") != before
            repository.git("checkout", "--quiet", f"v{last}", "--", "CHANGELOG.md")
            if unmerged := repository.git("diff", "--name-only", "--diff-filter=U"):
                repository.git("reset", "--quiet", "--hard")
                raise Problem(
                    f"{commit[:9]} does not fit onto v{last}: {', '.join(unmerged.splitlines())}. Make the branch {branch} "
                    f"by hand, with a section {version} in CHANGELOG.md, push it, and call this without commits"
                )
            if not fits and not changed:
                raise Problem(f"{commit[:9]} cannot be taken over, as a merge cannot")
        if not any(line.strip() for line in lines):
            raise Problem("the commits have no line in CHANGELOG.md, so nobody would know what the release is for")
        text = "\n".join(lines).strip()
        section = f"## {version}\n\n{text}\n\n"
        edit(repository, "CHANGELOG.md", lambda log: log[: HEADING.search(log).start()] + section + log[HEADING.search(log).start() :])
        subjects = "\n".join(f"- {repository.git('log', '-1', '--format=%s', commit)}" for commit in commits)
    else:
        repository.fetch()
        repository.checkout(f"origin/{branch}")
        top = news(repository, "HEAD")
        if not top or top[0] != version:
            raise Problem(f"CHANGELOG.md of {branch} does not begin with {version}")
        subjects = "The fix is in the commits before."
    if not commits and repository.version("HEAD") == version and news(repository, "HEAD")[1]:
        made = repository.commit("HEAD")
    else:
        date_changes(repository, version)
        raise_version(repository, last, version)
        repository.git("add", "--all")
        made = commit_all(repository, branch, f"Version {version}\n\nOn top of {last}:\n{subjects}", env, dry)
    state["run"].clear()
    state["run"][repository.name] = {"version": version, "from": branch, "prepared": made}
    state.save()
    said.append(f"{repository.name}: {version}, only this fix since {last}; branch {branch} ({made[:9]}), not for main")
    said.append(back_to_main(repository, version, made, main, env, dry))
    return said


def run_quietly(repository, *command):
    try:
        repository.git(*command)
        return True
    except Problem:
        return False


def back_to_main(repository, version, made, main, env, dry):
    """The changelog of main gets the section of the fix, and loses its lines from the next version."""
    log = repository.read(made, "CHANGELOG.md")
    text = sections(log)[0][2]
    section = HEADING.search(log)[0].strip() + f"\n\n{text}\n\n"
    repository.checkout(main)

    def change(there):
        for line in text.splitlines():
            if line.startswith(("- ", "  ")):
                there = there.replace(f"{line}\n", "", 1)
        released = next((h for h in HEADING.finditer(there) if h[1] in repository.versions()), None)
        at = released.start() if released else len(there)
        there = there[:at] + section + there[at:]
        # The next version, if nothing is left of it.
        return re.sub(r"^## (Unreleased|[\d.]+)[^\n]*\n\s*(?=## )", "", there, count=1, flags=re.MULTILINE)

    edit(repository, "CHANGELOG.md", change)
    branch = f"changes-of-{version}"
    commit = commit_all(repository, branch, f"Tell what {version} has fixed\n\nThe fix came out by itself, ahead of the next version.", env, dry)
    return f"for main: branch {branch} ({commit[:9]})"
