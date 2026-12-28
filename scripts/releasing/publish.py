"""Puts what is green on GitHub and looks at what arrived there. Each call first sees what is there
already, so nothing comes out twice and an interrupted one can be repeated."""

import json
import os
import time
import urllib.error
import urllib.request

from .family import Problem, github, run
from .work import digest

# Those of a release; NOTES.md is its text.
OWN = ("NOTES.md", "TITLE")


def tagged(repository, version):
    """The commit the tag names on GitHub, or None. An annotated tag comes in two lines, the second
    with its commit."""
    tag = f"refs/tags/v{version}"
    lines = run("git", "ls-remote", repository.url, tag, f"{tag}^{{}}").splitlines()
    return lines[-1].split()[0] if lines else None


def publish(work, repository, entry):
    """Returns what was done, in words."""
    version, commit = entry["version"], entry["commit"]
    if (there := tagged(repository, version)) and there != commit:
        raise Problem(f"v{version} is on GitHub already, with commit {there[:9]}")
    if work.dry:
        files = [] if repository.is_library else assets(work, repository, entry)
        return f"dry run: v{version} would name {commit[:9]}" + (f", with {', '.join(files)}" if files else "")
    if work.profile != "release":
        raise Problem(f"PROFILE={work.profile} is no release")
    if repository.is_library:
        if not there:
            repository.git("tag", "--force", "--annotate", f"v{version}", commit, "--message", f"{repository.name} {version}")
            repository.git("push", "--quiet", "origin", f"refs/tags/v{version}")
    else:
        release(work, repository, entry)
    if tagged(repository, version) != commit:
        raise Problem(f"v{version} on GitHub does not name {commit[:9]}")
    entry["published"] = time.strftime("%Y-%m-%d %H:%M")
    repository.fetch()
    return f"{repository.url}/releases/tag/v{version}"


def assets(work, repository, entry):
    folder = work.shelf(repository, entry["commit"], work.profile)
    return {file.name: file for file in sorted(folder.iterdir()) if file.name not in OWN}


def release(work, repository, entry):
    """The release stays a draft, which nobody sees, until all its files are there as they are here."""
    tag, files = f"v{entry['version']}", assets(work, repository, entry)
    folder = work.shelf(repository, entry["commit"], work.profile)

    def there():
        return next((r for r in github(f"repos/{repository.slug}/releases?per_page=50") if r["tag_name"] == tag), None)

    def arrived(is_so):
        """GitHub may list a change only some seconds after it was made."""
        for _ in range(30):
            if (found := there()) and is_so(found):
                return found
            time.sleep(2)
        if not found:
            raise Problem(f"GitHub does not list {tag} a minute after it was made")
        return found

    def wrong(found):
        sums = {asset["name"]: asset["digest"] for asset in found["assets"] if asset["state"] == "uploaded"}
        return [name for name, file in files.items() if sums.get(name) != f"sha256:{digest(file)}"]

    found = there()
    if not found:
        run("gh", "release", "create", tag, "--repo", repository.slug, "--draft", "--target", entry["commit"],
            "--title", (folder / "TITLE").read_text().strip(), "--notes-file", folder / "NOTES.md")  # fmt: skip
        found = arrived(lambda _: True)
    if found["draft"]:
        if found["target_commitish"] != entry["commit"]:
            raise Problem(f"there is a draft {tag} of another commit, {found['target_commitish'][:9]}: look at it")
        if missing := wrong(found):
            run("gh", "release", "upload", tag, "--repo", repository.slug, "--clobber", *(files[name] for name in missing))
            found = arrived(lambda found: not wrong(found))
        if missing := wrong(found):
            raise Problem(f"{', '.join(missing)} did not arrive on GitHub as they are here; the draft {tag} is not published")
        run("gh", "release", "edit", tag, "--repo", repository.slug, "--draft=false", "--latest")
        found = arrived(lambda found: not found["draft"])
    if found["draft"] or wrong(found) or len(found["assets"]) != len(files):
        raise Problem(f"{tag} on GitHub differs from what was tested: {', '.join(wrong(found)) or 'other files'}")


def crates(work, repository, dry):
    """The crates of the newest released version on crates.io. What is there stays for ever. `crates` in
    family.toml names the variable with the token, which only `cargo publish` gets."""
    if not repository.versions():
        raise Problem(f"{repository.name} has no release")
    version = repository.versions()[0]
    commit = repository.commit(f"v{version}")
    repository.checkout(commit)
    listed = json.loads(run("cargo", "metadata", "--no-deps", "--format-version=1", "--locked", cwd=repository.folder))
    names = [p["name"] for p in listed["packages"] if p["publish"] != []]
    missing = [name for name in names if version not in on_crates_io(name)]
    if not missing:
        return f"{', '.join(names)} {version} are on crates.io already"
    ok, _, log = work.command(repository, "packages for crates.io", ["scripts/packed.sh"], {}, 60)
    if not ok:
        raise Problem(f"the packages do not build, see {log}")
    if dry or not repository.config.get("crates"):
        return f"{', '.join(missing)} {version} would go to crates.io" + ("" if dry else "; switched off, no `crates` in family.toml")
    if not (token := os.environ.get(repository.config["crates"])):
        raise Problem(f"{', '.join(missing)} {version} not on crates.io yet: {repository.config['crates']} is not set")
    command = ["cargo", "publish", "--locked", "--no-verify", *(word for name in missing for word in ("--package", name))]
    ok, _, log = work.command(repository, "crates.io", command, {"CARGO_REGISTRY_TOKEN": token}, 60)
    if left := [name for name in names if version not in on_crates_io(name)]:
        raise Problem(f"{', '.join(left)} {version} not on crates.io yet, see {log}")
    return f"{', '.join(missing)} {version} are on crates.io"


def on_crates_io(name):
    """The versions of a crate that are there."""
    folder = f"{len(name)}" if len(name) < 3 else f"3/{name[0]}" if len(name) == 3 else f"{name[:2]}/{name[2:4]}"
    try:
        with urllib.request.urlopen(f"https://index.crates.io/{folder}/{name}") as answer:
            return {json.loads(line)["vers"] for line in answer.read().decode().splitlines() if line}
    except urllib.error.HTTPError as error:
        if error.code == 404:
            return set()
        raise
