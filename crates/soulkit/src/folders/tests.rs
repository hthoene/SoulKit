use std::collections::BTreeMap;
use std::fs;
use std::io::{self, ErrorKind};
use std::path::Path;

use super::*;
use crate::testing::{Loss, Tree, folder};

/// A folder with files of no, one and several pieces, and one that no copy shall have.
fn tree() -> Tree {
    Tree::new()
        .file("worlds/a/level.dat", "level")
        .file("worlds/a/uid.dat", "7")
        .file("worlds/a/region/r.0.0.mca", [b'x'; 40])
        .file("worlds/a/region/r.0.1.mca", "")
        .folder("worlds/a/poi")
        .file("worlds/b/level.dat", "another")
        .folder("work")
}

/// What the copy of it holds.
fn copied() -> BTreeMap<std::path::PathBuf, Option<Vec<u8>>> {
    let mut whole = tree().below("worlds/a");
    whole.remove(Path::new("uid.dat"));
    whole
}

fn failed(error: io::Error) -> Failure {
    Failure::Disk {
        path: "".into(),
        error,
    }
}

fn renamed(disk: &dyn Disk, from: &str, to: &str) -> Result<(), Failure> {
    let (from, to) = (Path::new(from), Path::new(to));
    rename(disk, from, to).map_err(failed)?;
    flush_rename(disk, from, to).map_err(failed)
}

/// As the documentation of the module says it.
fn bring(disk: &dyn Disk) -> Result<(), Failure> {
    let copy = Work::copy(Path::new("worlds/a"), Path::new("work/1"));
    copy.leave_out(["uid.dat"]).run(disk)?;
    renamed(disk, "work/1", "worlds/c")
}

fn take(disk: &dyn Disk) -> Result<(), Failure> {
    renamed(disk, "worlds/a", "work/2")?;
    Work::delete(Path::new("work/2")).run(disk).map(|_| ())
}

fn is_untouched(tree: &Tree) -> bool {
    let old = self::tree();
    ["worlds/a", "worlds/b"].map(|path| old.below(path))
        == ["worlds/a", "worlds/b"].map(|path| tree.below(path))
}

/// What a caller does at the next start.
fn clean_up(tree: &Tree) {
    for left in ["work/1", "work/2"] {
        Work::delete(Path::new(left)).run(tree).unwrap();
    }
    assert!(tree.below("work").is_empty());
}

#[test]
fn a_copy_in_its_place_is_whole_after_any_cut() {
    tree().cut_everywhere(
        |tree| bring(tree),
        |tree, is_done| {
            assert!(is_untouched(tree));
            clean_up(tree);
            if tree.has("worlds/c") {
                assert_eq!(tree.below("worlds/c"), copied());
            } else {
                assert!(!is_done);
                bring(tree).unwrap();
            }
        },
    );
}

#[test]
fn a_folder_is_in_its_place_as_a_whole_or_not_at_all_after_any_cut() {
    tree().cut_everywhere(
        |tree| take(tree),
        |tree, is_done| {
            if tree.has("worlds/a") {
                assert!(is_untouched(tree) && !is_done);
                take(tree).unwrap();
            }
            assert!(!is_done || !tree.has("work/2"));
            clean_up(tree);
            assert_eq!(tree.below("worlds/b"), self::tree().below("worlds/b"));
        },
    );
}

#[test]
fn deleting_goes_on_after_any_cut_and_failure() {
    let delete = |tree: &Tree| Work::delete(Path::new("worlds/a")).run(tree).map(|_| ());
    let check = |tree: &Tree| {
        delete(tree).unwrap();
        for loss in Loss::ALL {
            assert!(!tree.restart(loss).has("worlds/a"));
        }
    };
    tree().cut_everywhere(delete, |tree, is_done| {
        assert!(!is_done || !tree.has("worlds/a"));
        check(tree);
    });
    let counted = tree();
    delete(&counted).unwrap();
    for step in 1..=counted.steps() {
        let tree = tree().fail_at(step, ErrorKind::PermissionDenied);
        delete(&tree).unwrap_err();
        check(&tree);
    }
}

#[test]
fn a_file_is_the_old_or_the_new_one_after_any_cut() {
    for old in [None, Some("old")] {
        let path = Path::new("work/intents/1.toml");
        let mut tree = tree();
        if let Some(old) = old {
            tree = tree.file(path, old);
        }
        tree.cut_everywhere(
            |tree| write(tree, path, b"the new content"),
            |tree, is_done| match tree.has(path).then(|| tree.content(path)) {
                Some(new) if new == b"the new content" => {}
                found => assert!(!is_done && found.as_deref() == old.map(str::as_bytes)),
            },
        );
    }
}

#[test]
fn a_copy_fails_at_any_step_without_harm() {
    let counted = tree();
    bring(&counted).unwrap();
    for step in 1..=counted.steps() {
        let tree = tree().fail_at(step, ErrorKind::PermissionDenied);
        bring(&tree).unwrap_err();
        assert!(is_untouched(&tree));
        clean_up(&tree);
        // Only the flushing after the rename comes that late.
        assert!(!tree.has("worlds/c") || tree.below("worlds/c") == copied());
    }
}

#[test]
fn a_full_disk_ends_a_copy_and_gives_its_room_back() {
    let bytes = 45;
    for room in 0..bytes {
        let tree = tree().room(room);
        let mut copy =
            Work::copy(Path::new("worlds/a"), Path::new("work/1")).leave_out(["uid.dat"]);
        let error = loop {
            match copy.go_on(&tree) {
                Ok(done) => assert!(done.is_some()),
                Err(error) => break error,
            }
        };
        let is_full = |error: &io::Error| error.kind() == ErrorKind::StorageFull;
        assert!(matches!(&error, Failure::Disk { error, .. } if is_full(error)));
        // It must not go on without the file that did not fit.
        copy.go_on(&tree).unwrap_err();
        clean_up(&tree);
        assert!(is_untouched(&tree));
        write(&tree, Path::new("rest"), &vec![0; room]).unwrap();
    }
    bring(&tree().room(bytes)).unwrap();
}

#[test]
fn another_disk_is_noticed() {
    let tree = tree().disk("other", 1).disk("worlds/a/mounted", 2);
    let can = |from: &str, to: &str| can_rename(&tree, from.as_ref(), to.as_ref()).unwrap();
    assert!(can("work/try", "worlds/try"));
    assert!(!can("work/try", "other/try"));
    assert!(tree.below("work").is_empty() && !tree.has("worlds/try"));
    let error = rename(&tree, "worlds/b".as_ref(), "other/b".as_ref()).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::CrossesDevices);
    // A part of the folder that lies elsewhere is not deleted with it.
    let error = Work::delete("worlds/a".as_ref()).run(&tree).unwrap_err();
    assert!(matches!(error, Failure::Foreign { path } if path == Path::new("worlds/a/mounted")));
    // An empty folder that a crash left behind does not matter.
    let tree = self::tree().folder("work/try").folder("worlds/try");
    assert!(can_rename(&tree, "work/try".as_ref(), "worlds/try".as_ref()).unwrap());
}

#[test]
fn what_is_there_stays() {
    let tree = tree();
    let error = rename(&tree, "worlds/a".as_ref(), "worlds/b".as_ref()).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::AlreadyExists);
    for to in ["worlds/b", "worlds/a/region/copy", "worlds/a"] {
        Work::copy("worlds/a".as_ref(), to.as_ref())
            .run(&tree)
            .unwrap_err();
    }
    for path in ["", "/", ".."] {
        Work::delete(path.as_ref()).run(&tree).unwrap_err();
    }
    Work::copy("missing".as_ref(), "work/1".as_ref())
        .run(&tree)
        .unwrap_err();
    assert!(is_untouched(&tree) && tree.below("work").is_empty());
}

#[test]
fn folders_too_deep_are_refused() {
    let deep = vec!["d"; 100].join("/");
    let tree = Tree::new().folder(&deep);
    Work::size("d".as_ref()).run(&tree).unwrap_err();
    Work::size("d".as_ref())
        .run(&Tree::new().folder(&deep[..100]))
        .unwrap();
}

#[test]
fn real_folders_are_copied_measured_and_deleted() {
    let folder = folder("folders-real");
    let (from, to) = (folder.join("a"), folder.join("b"));
    // More than two pieces, and different everywhere.
    let large: Vec<u8> = (0..5_000_000_u32).flat_map(u32::to_le_bytes).collect();
    write(&RealDisk, &from.join("region/r.0.0.mca"), &large).unwrap();
    write(&RealDisk, &from.join("level.dat"), b"").unwrap();
    write(&RealDisk, &from.join("data/session.lock"), b"x").unwrap();
    fs::create_dir(from.join("poi")).unwrap();
    let bytes = large.len() as u64;
    let whole = Size {
        files: 3,
        bytes: bytes + 1,
        foreign: 0,
    };
    assert_eq!(Work::size(&from).run(&RealDisk).unwrap(), whole);
    let copy = Work::copy(&from, &to).leave_out([Path::new("data").join("session.lock")]);
    let copied = Size {
        files: 2,
        bytes,
        foreign: 0,
    };
    assert_eq!(copy.run(&RealDisk).unwrap(), copied);
    let is_same = fs::read(to.join("region/r.0.0.mca")).unwrap() == large;
    assert!(is_same);
    assert!(to.join("poi").is_dir() && fs::read_dir(to.join("data")).unwrap().count() == 0);
    assert_eq!(Work::delete(&from).run(&RealDisk).unwrap(), whole);
    assert!(!from.exists());
    assert_eq!(Work::delete(&from).run(&RealDisk).unwrap(), Size::default());
    rename(&RealDisk, &to, &from).unwrap();
    flush_rename(&RealDisk, &to, &from).unwrap();
    assert!(can_rename(&RealDisk, &from.join("try"), &folder.join("try")).unwrap());
    assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);
}

#[cfg(unix)]
type Make<'a> = &'a dyn Fn(&Path);

#[cfg(unix)]
#[test]
fn links_and_special_files_lead_nowhere() {
    use std::os::unix::{fs::symlink, net::UnixListener};

    let folder = folder("folders-links");
    let (world, outside) = (folder.join("w"), folder.join("outside"));
    write(&RealDisk, &outside.join("file"), b"precious").unwrap();
    let odd: [(&str, Make<'_>); 5] = [
        ("folder", &|path| symlink(&outside, path).unwrap()),
        ("file", &|path| symlink(outside.join("file"), path).unwrap()),
        ("nothing", &|path| symlink("missing", path).unwrap()),
        ("circle", &|path| symlink(".", path).unwrap()),
        ("socket", &|path| drop(UnixListener::bind(path).unwrap())),
    ];
    let expected = Size {
        files: 1,
        bytes: 5,
        foreign: 1,
    };
    for (name, make) in odd {
        write(&RealDisk, &world.join("level.dat"), b"level").unwrap();
        make(&world.join(name));
        assert_eq!(Work::size(&world).run(&RealDisk).unwrap(), expected);
        let part = folder.join("part");
        let error = Work::copy(&world, &part).run(&RealDisk).unwrap_err();
        assert!(matches!(error, Failure::Foreign { path } if path.ends_with(name)));
        Work::delete(&part).run(&RealDisk).unwrap();
        // Without it the folder can be copied.
        Work::copy(&world, &part)
            .leave_out([name])
            .run(&RealDisk)
            .unwrap();
        Work::delete(&part).run(&RealDisk).unwrap();
        assert_eq!(Work::delete(&world).run(&RealDisk).unwrap(), expected);
        assert!(!world.exists());
        assert_eq!(fs::read(outside.join("file")).unwrap(), b"precious");
    }
    // A folder that is a link itself is read, and deleted as a link.
    symlink(&outside, &world).unwrap();
    assert_eq!(Work::size(&world).run(&RealDisk).unwrap().bytes, 8);
    Work::copy(&world, &folder.join("part"))
        .run(&RealDisk)
        .unwrap();
    // A copy into itself is noticed through the link, too.
    Work::copy(&outside, &world.join("copy"))
        .run(&RealDisk)
        .unwrap_err();
    Work::delete(&world).run(&RealDisk).unwrap();
    assert!(!world.exists() && outside.join("file").exists());
}
