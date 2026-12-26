//! A child process writes here and is killed or runs out of space, as a server would.

use std::env;
use std::fs;
use std::io::{BufRead as _, BufReader, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::thread;

use super::*;
use crate::testing::{Rng, folder};

/// Names with numbers, read by hand as `soulkit` has no serde.
#[derive(Clone, Debug, Default, PartialEq)]
struct Data(Vec<(String, u64)>);

impl Record for Data {
    fn read(json: &str) -> Result<Self, String> {
        let json: serde_json::Value = serde_json::from_str(json).map_err(|e| e.to_string())?;
        let all = json.as_object().ok_or("no object")?.iter();
        let number = |(name, it): (&String, &serde_json::Value)| {
            // The second one is what the field was called before; both at once are a mistake.
            let number = match (it.get("n"), it.get("number")) {
                (Some(n), None) | (None, Some(n)) => n.as_u64(),
                _ => None,
            };
            Some((name.clone(), number?))
        };
        let all = all.map(number).collect::<Option<_>>();
        all.map(Self).ok_or_else(|| "no number".to_owned())
    }

    fn write(&self) -> Result<String, String> {
        let all = self.0.iter();
        let all = all.map(|(name, n)| (name.clone(), serde_json::json!({ "n": n })));
        let all: serde_json::Map<_, _> = all.collect();
        serde_json::to_string_pretty(&all).map_err(|e| e.to_string())
    }
}

impl Data {
    fn set(&mut self, name: &str, n: u64) {
        self.0.retain(|(known, _)| known != name);
        self.0.push((name.to_owned(), n));
        self.0.sort();
    }

    fn number(&self, name: &str) -> Option<u64> {
        let mut all = self.0.iter();
        all.find(|(known, _)| known == name).map(|(_, n)| *n)
    }
}

fn open(path: &Path) -> OneRecord<Data> {
    let (record, problem) = OneRecord::open(path);
    assert_eq!(problem, None);
    record
}

fn key(problem: Option<&Problem>) -> &str {
    use crate::message::Content;
    match problem.map(|problem| &problem.what.content) {
        Some(Content::Key(key, _)) => key,
        _ => "",
    }
}

fn names(folder: &Path) -> Vec<String> {
    let all = fs::read_dir(folder).unwrap();
    let mut all: Vec<_> = all
        .map(|file| file.unwrap().file_name().into_string().unwrap())
        .collect();
    all.sort();
    all
}

#[test]
fn changes_are_there_at_once_and_in_the_file_later() {
    let path = folder("one-later").join("a/data.json");
    let data = open(&path);
    let before = data.get();
    for n in 0..5 {
        data.change(|all| all.set("a", n));
    }
    assert_eq!((before.0.len(), data.get().number("a")), (0, Some(4)));
    assert!(data.is_due() && !path.exists());
    data.save().unwrap();
    assert!(!data.is_due());
    assert_eq!(*open(&path).get(), *data.get());
}

#[test]
fn what_changes_nothing_writes_nothing() {
    let path = folder("one-nothing").join("data.json");
    let data = open(&path);
    assert_eq!(data.change_now(|_| Err::<(), _>("no")).unwrap(), Err("no"));
    data.change(|_| ());
    data.save().unwrap();
    assert!(!data.is_due() && !path.exists());
}

#[test]
fn a_change_that_cannot_be_written_is_none() {
    let folder = folder("one-blocked");
    let path = folder.join("data.json");
    let data = open(&path);
    data.change_now(|all| all.set("a", 1)).unwrap();
    fs::create_dir(folder.join("data.json.part")).unwrap();
    let error = data.change_now(|all| all.set("a", 2)).unwrap_err();
    assert!(error.to_string().starts_with("data.json: "), "{error}");
    assert_eq!(data.get().number("a"), Some(1));
    assert!(!data.is_due());

    // One for later stays due until it is written.
    data.change(|all| all.set("a", 3));
    assert!(data.save().is_err() && data.is_due());
    fs::remove_dir(folder.join("data.json.part")).unwrap();
    assert_eq!(data.finish(), None);
    assert_eq!(open(&path).get().number("a"), Some(3));
}

#[test]
fn a_change_during_the_writing_of_another_is_not_lost() {
    let path = folder("one-between").join("data.json");
    let data = open(&path);
    let runs = AtomicU32::new(0);
    data.change_now(|all| {
        if runs.fetch_add(1, Ordering::Relaxed) == 0 {
            // The tick is not held up by whoever writes.
            thread::scope(|scope| {
                scope.spawn(|| data.change(|all| all.set("tick", 1)));
            });
        }
        all.set("now", 1);
    })
    .unwrap();
    assert_eq!(runs.into_inner(), 2);
    let both = [Some(1), Some(1)];
    assert_eq!(["now", "tick"].map(|name| data.get().number(name)), both);
    assert_eq!(open(&path).get().number("now"), Some(1));
    assert!(data.is_due());
    data.save().unwrap();
    assert_eq!(*open(&path).get(), *data.get());
}

#[test]
fn no_change_is_lost_between_threads() {
    let path = folder("one-threads").join("data.json");
    let data = open(&path);
    let more = |all: &mut Data| {
        let n = all.number("a").unwrap_or(0);
        all.set("a", n + 1);
    };
    thread::scope(|scope| {
        for _ in 0..2 {
            scope.spawn(|| (0..1000).for_each(|_| data.change(more)));
            scope.spawn(|| (0..20).for_each(|_| data.change_now(more).unwrap()));
        }
        scope.spawn(|| (0..20).for_each(|_| data.save().unwrap()));
    });
    assert_eq!(data.get().number("a"), Some(2040));
    assert_eq!(data.finish(), None);
    assert_eq!(*open(&path).get(), *data.get());
}

#[test]
fn a_damaged_or_cut_off_file_is_put_aside() {
    let folder = folder("one-damaged");
    let path = folder.join("data.json");
    open(&path).change_now(|all| all.set("a", 1)).unwrap();
    let whole = fs::read(&path).unwrap();
    let mut damaged: Vec<Vec<u8>> = (0..whole.len()).map(|end| whole[..end].to_vec()).collect();
    damaged.push(vec![0xff; 9]);
    damaged.push(vec![0; whole.len()]);
    for (index, content) in damaged.iter().enumerate() {
        fs::write(&path, content).unwrap();
        let (data, problem) = OneRecord::<Data>::open(&path);
        assert_eq!(key(problem.as_ref()), "common.record.damaged");
        assert_eq!(data.get().0, []);
        data.change_now(|all| all.set("b", 2)).unwrap();
        assert_eq!(open(&path).get().number("b"), Some(2));
        assert_eq!(names(&folder).len(), index + 2);
    }
    let first = fs::read(folder.join("data.json.damaged")).unwrap();
    assert_eq!(first, damaged[0]);
}

#[test]
fn a_file_that_cannot_be_read_stays() {
    // A folder is one also for whoever may read everything.
    let folder = folder("one-unread");
    let path = folder.join("data.json");
    fs::create_dir(&path).unwrap();
    let (data, problem) = OneRecord::<Data>::open(&path);
    assert_eq!(key(problem.as_ref()), "common.record.unread");
    assert!(data.change_now(|all| all.set("a", 1)).is_err());
    assert_eq!(data.get().0, []);

    // It can be read again, but nobody has: it stays, and what is new goes beside it.
    fs::remove_dir(&path).unwrap();
    let old = r#"{"old":{"n":1}}"#;
    fs::write(&path, old).unwrap();
    data.change(|all| all.set("a", 1));
    assert!(data.save().is_err());
    assert_eq!(key(data.finish().as_ref()), "common.record.unsaved");
    assert_eq!(fs::read_to_string(&path).unwrap(), old);
    let beside = open(&folder.join("data.json.unsaved"));
    assert_eq!(beside.get().number("a"), Some(1));
}

#[test]
fn what_a_later_version_has_written_stays() {
    let path = folder("one-later-version").join("data.json");
    let file = r#"{"a":{"n":1,"color":"red"},"b":{"n":2,"color":"blue"}}"#;
    fs::write(&path, file).unwrap();
    let data = open(&path);
    data.change_now(|all| all.set("a", 5)).unwrap();
    let text = fs::read_to_string(&path).unwrap();
    assert!(text.contains("red") && text.contains("blue") && text.contains("\n  "));

    // Something new with an old name is not what was there before.
    data.change_now(|all| all.0.retain(|(name, _)| name != "a"))
        .unwrap();
    data.change_now(|all| all.set("a", 6)).unwrap();
    let text = fs::read_to_string(&path).unwrap();
    assert!(!text.contains("red") && text.contains("blue"), "{text}");
}

#[test]
fn a_field_with_a_new_name_does_not_make_the_file_unreadable() {
    let path = folder("one-renamed").join("data.json");
    fs::write(&path, r#"{"a":{"number":1}}"#).unwrap();
    open(&path).change_now(|all| all.set("b", 2)).unwrap();
    assert_eq!(open(&path).get().number("a"), Some(1));
}

#[test]
fn an_edit_is_not_written_over_and_counts_when_it_is_read_again() {
    let folder = folder("one-edited");
    let path = folder.join("data.json");
    let data = open(&path);
    data.change_now(|all| all.set("a", 1)).unwrap();
    assert_eq!(data.reload(), None);

    let edited = r#"{"b":{"n":7}}"#;
    fs::write(&path, edited).unwrap();
    assert!(data.change_now(|all| all.set("a", 2)).is_err());
    data.change(|all| all.set("a", 3));
    assert!(data.save().is_err());
    assert_eq!(fs::read_to_string(&path).unwrap(), edited);

    // With a mistake in it everything stays as it was.
    fs::write(&path, "{").unwrap();
    assert_eq!(key(data.reload().as_ref()), "common.record.kept");
    assert!(data.save().is_err());
    assert_eq!(data.get().number("a"), Some(3));
    assert_eq!(fs::read_to_string(&path).unwrap(), "{");

    fs::write(&path, edited).unwrap();
    let notice = data.reload().unwrap();
    assert_eq!(key(Some(&notice)), "common.record.were-unsaved");
    assert!(notice.is_notice() && !data.is_due());
    assert_eq!(data.get().0, [("b".to_owned(), 7)]);
    let beside = open(&folder.join("data.json.unsaved"));
    assert_eq!(beside.get().number("a"), Some(3));
    data.change_now(|all| all.set("a", 4)).unwrap();
    assert_eq!(open(&path).get().0.len(), 2);
}

/// Where the child works, and how long its file is.
const CHILD: &str = "SOULKIT_ONE_RECORD_CHILD";
/// Entries that all have the same number, so that a mixture of two states can be told.
const ENTRIES: u64 = 3000;

/// Not a test of its own: what the two below run in another process. Says each number that is on
/// the disk, and stops at the first one that cannot be written.
#[test]
fn child_that_writes() {
    let Some(path) = env::var_os(CHILD).map(PathBuf::from) else {
        return;
    };
    let data = open(&path);
    let mut n = data.get().number("0").unwrap_or(0);
    let is_written = |n: u64| {
        // Longer from time to time.
        let entries = ENTRIES + n % 7 * 100;
        let all = (0..entries).map(|entry| (entry.to_string(), n)).collect();
        data.change_now(|data| *data = Data(Vec::clone(&all)))
    };
    loop {
        n += 1;
        if let Err(error) = is_written(n) {
            assert_eq!(data.get().number("0").unwrap_or(0), n - 1);
            println!("\nstopped {error}");
            return;
        }
        println!("\nwritten {n}");
        std::io::stdout().flush().unwrap();
    }
}

fn child(command: &mut Command, path: &Path) -> Command {
    let mut child = Command::new(command.get_program());
    child.args(command.get_args());
    child.args([
        "--exact",
        "--nocapture",
        "records::one_tests::child_that_writes",
    ]);
    child.env(CHILD, path).stdout(Stdio::piped());
    child
}

/// The number that all entries have.
fn whole(data: &Data) -> u64 {
    let n = data.number("0").unwrap_or(0);
    assert!(data.0.iter().all(|(_, other)| *other == n));
    assert_eq!(
        data.0.len() as u64,
        if n == 0 { 0 } else { ENTRIES + n % 7 * 100 }
    );
    n
}

#[test]
fn whoever_is_killed_while_writing_leaves_a_whole_file() {
    let folder = folder("one-killed");
    thread::scope(|scope| {
        for seed in 0..4 {
            let folder = folder.join(seed.to_string());
            scope.spawn(move || kill_again_and_again(&folder, seed));
        }
    });
}

fn kill_again_and_again(folder: &Path, seed: u64) {
    let path = folder.join("data.json");
    let mut random = Rng::new(seed);
    let mut last = 0;
    for _ in 0..10 {
        let program = env::current_exe().unwrap();
        let mut child = child(&mut Command::new(program), &path).spawn().unwrap();
        let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
        let mut said = || {
            let mut numbers = lines.by_ref().map(Result::unwrap);
            numbers.find_map(|line| line.strip_prefix("written ")?.parse::<u64>().ok())
        };
        let mut written = 0;
        for _ in 0..=random.below(3) {
            written = said().unwrap();
        }
        // Somewhere in the next writing, not always at its start.
        for _ in 0..random.below(3_000_000) {
            std::hint::spin_loop();
        }
        child.kill().unwrap();
        child.wait().unwrap();
        while let Some(more) = said() {
            written = more;
        }
        let n = whole(&open(&path).get());
        // What it has said is there; the next one may be.
        assert!(n >= written && n > last, "{written} was said, {n} is there");
        last = n;
        assert!(names(folder).len() <= 2, "{:?}", names(folder));
    }
}

/// The system lets no file of the child grow beyond some size. That ends a write in the middle and
/// with an error, as a full disk does.
#[cfg(unix)]
#[test]
fn a_disk_that_is_full_leaves_the_old_file() {
    let folder = folder("one-full");
    let path = folder.join("data.json");
    open(&path).change_now(|all| all.set("0", 0)).unwrap();
    let before = fs::read(&path).unwrap();
    let mut shell = Command::new("sh");
    let script = "trap '' XFSZ; ulimit -f 40; exec \"$0\" \"$@\"";
    shell.arg("-c").arg(script).arg(env::current_exe().unwrap());
    let done = child(&mut shell, &path).output().unwrap();
    let said = String::from_utf8_lossy(&done.stdout);
    assert!(
        done.status.success() && said.contains("stopped data.json: "),
        "{said}"
    );
    assert!(!said.contains("written"));
    assert_eq!(fs::read(&path).unwrap(), before);
    // Nothing stays that would keep the disk full.
    assert!(!folder.join("data.json.part").exists());
}
