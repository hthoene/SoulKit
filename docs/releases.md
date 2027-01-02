# Releases

`scripts/releases.py` releases this library and all plugins built with it: every second day what has changed for users, and an important fix at once. `scripts/releasing/family.toml` says which repositories there are, in which order, and what has to be green before one of them comes out. A new plugin is an entry there and nothing else.

```sh
scripts/releases.py due        # what has changed since the last releases, and what stands in the way
scripts/releases.py prepare    # versions, dates and pins, as a branch for each repository
scripts/releases.py publish    # waits until they are on main, builds, tests, publishes
```

```mermaid
flowchart LR
    prepare --> land[branches land on main] --> build[packages of each commit] --> test[all tests with exactly these packages] --> together[all plugins on one server] --> publish[tag, release, comparison with GitHub]
    fix[fix, off the last release] --> build
```

## What it goes by

- **CHANGELOG.md decides.** Everything users notice has its line under the next version, `## <version>` without a date. No line, no release: `due` lists commits to the code of a repository that has none. A section `## Unreleased` gets its number from its lines: only `Fixed` raises the last number, everything else the middle one. `prepare SoulKit=0.9.0` names another one.
- **The library comes first,** and all plugins get the same commit of it, with the shared files. A plugin with nothing but that gets the branch and no release.
- **What is not released holds a release up:** a commit of Soulshale, its WebAssembly layer or the library that no released version has.
- **The commit that is built is the one that is tested and gets the tag.** Packages are built once, for all systems. All tests run with them and with nothing from the environment that would name another server or layer. Where a release has no WASM build the tests get one of the same commit.
- **Packages are built beside the tests,** one plugin after another and always ahead of them: the tests mostly wait for their servers. So there are never more than one build and one test at a time. If the library is red, the builds end.
- **If the compiler cache breaks off while packages or what the tests need are built, that is done once more** by itself. The result names the log of the first time. `check.sh` and the tests are not repeated: one that fails now and then would pass unseen.
- **The released WebAssembly layer is downloaded once** and given to the servers of all tests, the newest one that a plugin of the release or one beside it needs. Only the server with all plugins together gets it by itself, as on a server of people.
- **Beside a plugin stand the others as people have them:** the new package if it is green already, else the released one.
- **A red repository stays back and the others come out.** Its released version is then tried with them, on the newest Soulshale one of them needs. If all plugins together are red, nothing comes out.
- **What stands in `held` in `family.toml` is tested and not published.** Once its name is gone from there, the next `publish` brings out what was tested, without testing it again.
- **A plugin built for another Soulshale than the new library keeps the library it names,** if that is a released one, and comes out with it: nobody needs a newer server for nothing. `prepare` names both. A plugin moves on when its main names the library for the newer Soulshale. If what it names is not released, it is not prepared.
- **On GitHub a release is a draft** until all its files are there with the checksums they have here. Then it is published and compared once more.

What GitHub has to do itself comes after that and by hand: the result names it (`then` in `family.toml`). For SoulPanel that is the container image, which the workflow *Docker* publishes for the tag of the release.

Every step is kept with its content in `.scratch/family` beside this repository, or the folder `FAMILY` names. After an interruption or a red test `publish` goes on where it stopped: what is green for the same content is not repeated, and what is published never. If main has gone on after a red test, the newest commit is taken. The logs lie in `logs/`, the last result in `result.txt`.

Every call cleans up when it ends, green or red: the clones and what was compiled go, logs and finished packages stay, the packages for 14 days. Only a dry run that is not over keeps its clones, since its commits are nowhere else. `build`, `test` and `publish` first look whether 40 GB are free, and otherwise say so and do nothing.

## An important fix alone

```sh
scripts/releases.py fix <repository> <commit>...
scripts/releases.py publish
```

The commits have to be on main, each with its line in the changelog. `fix` puts them on top of the last release, on the branch `release-<version>`, which never lands on main. It also makes the branch `changes-of-<version>`, which does: there the lines move from the next version to the one of the fix. If a commit does not fit, make the branch by hand, push it, and call `fix <repository>` without commits.

## crates.io

The last step of `publish` puts the crates of the newest released version of the library there, after `scripts/packed.sh`, if they are not there yet. `crates` in `family.toml` names the variable that holds the token; tests and builds do not get it. If this step fails, everything on GitHub is out all the same, and `scripts/releases.py crates` or the next `publish` makes up for it. A version there stays for ever.

## Trying it out

With `--dry-run` nothing leaves the machine: branches stay in the clones, builds take the commits from there, and `publish` says what it would do. `PROFILE=trial` builds much faster and is never published.
