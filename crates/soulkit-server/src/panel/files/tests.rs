//! Files on their way, and everything somebody can do wrong with them, on purpose or not.

use std::fs;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use sha2::{Digest as _, Sha256};
use soulkit::testing::folder;
use soulkit_api::panel::testing::Trial;
use soulkit_api::panel::{
    Asked, Asks, End, Export as Fetch, Import as Bring, Incoming, MOST_PIECE, Mark, Order, Outcome,
    Outgoing, Owner as _, Person, Press, Pressed, Reader, Taken,
};
use soulkit_api::{Fault, Reason, Refused};
use soulshale_plugin::calls::Data;

use super::super::{Pages, Panel, Settings};
use super::*;

soulkit::settings! {
    /// Settings.
    struct Names {
        /// Whether there are some.
        open: bool = true => soulkit::config::Switch; mark(normal),
    }
}

/// A plugin with a list of names, which come in and go out as files.
struct List {
    folder: PathBuf,
    names: Arc<Mutex<Vec<String>>>,
    pages: Pages,
}

fn list(name: &str) -> List {
    let folder = folder(name);
    let (settings, _) = soulkit::config::Current::<Names>::open(folder.join("config.toml"));
    let names = Arc::new(Mutex::new(vec!["ada".to_owned()]));
    let (there, out) = (Arc::clone(&names), Arc::clone(&names));
    let import = Import::new("bring", "Import", ["txt"], 1 << 20, move |file| {
        let new: Vec<_> = file.text()?.lines().map(str::to_owned).collect();
        assert!(!new.iter().any(|name| name == "stumble"));
        let there = Arc::clone(&there);
        let mark = if new.iter().any(|name| name.starts_with('/')) {
            Mark::Power
        } else {
            Mark::Careful
        };
        let plan = Plan::new(format!("{} names", new.len()), move |_| {
            if new.is_empty() {
                return Err(Refused::new(Reason::Conflict, "they are others by now"));
            }
            *there.lock().unwrap() = new;
            Ok(Pressed::text("There they are."))
        });
        Ok(plan.mark(mark))
    });
    let export = Export::new("fetch", "Export", "names.txt", move |file| {
        for name in out.lock().unwrap().iter() {
            file.line(name)?;
        }
        Ok(())
    });
    let page = Settings::new("names", "Names", &Arc::new(settings))
        .import(import.mark(Mark::Careful))
        .export(export.mark(Mark::Normal));
    let pages = Panel::new("list")
        .folder(folder.join("files"))
        .settings(page);
    List {
        pages: pages.pages(),
        names,
        folder,
    }
}

impl List {
    fn reader(&self) -> Reader<'_> {
        let asked = Asked::by(Person::new(Asks::Console));
        let ask = |function: &str, request: Data| Ok(self.pages.answer(function, &request));
        Reader::new(ask, asked).owner_can(vec!["file-1".to_owned()])
    }

    fn bring(&self, request: Bring) -> Result<Taken, Refused> {
        self.reader().import(request).map_err(refusal)
    }

    fn begin(&self, id: &str, name: &str, bytes: u64) -> Result<Taken, Refused> {
        self.bring(Bring::begin(
            id,
            Incoming::new("names", "bring", name, bytes),
        ))
    }

    /// A short one, up to the preview.
    fn send(&self, id: &str, content: &[u8]) -> Result<Taken, Refused> {
        self.begin(id, "names.txt", len(content))?;
        self.bring(Bring::piece(id, 0, content.to_vec()))?;
        self.bring(Bring::end(id, sum(content)))
    }

    fn press(&self, id: &str, file: &str) -> Result<Outcome<Pressed>, Refused> {
        let press = Press::new(id, "names", "bring").file(file);
        self.reader().press(press).map_err(refusal)
    }

    fn on_disk(&self) -> usize {
        fs::read_dir(self.folder.join("files")).map_or(0, Iterator::count)
    }

    fn names(&self) -> Vec<String> {
        self.names.lock().unwrap().clone()
    }
}

#[allow(clippy::needless_pass_by_value, reason = "for `map_err`")]
fn refusal(fault: Fault) -> Refused {
    fault
        .refused()
        .cloned()
        .unwrap_or_else(|| panic!("{fault}"))
}

fn len(content: &[u8]) -> u64 {
    content.len().try_into().unwrap()
}

fn sum(content: &[u8]) -> String {
    let sum = Sha256::digest(content);
    super::store::hex(&sum).to_uppercase()
}

#[test]
fn files_keep_to_the_interface() {
    let list = list("files-trial");
    assert_eq!(Trial::new(&list.pages).run().pages, 1);
    assert_eq!((list.on_disk(), list.names()), (0, vec!["ada".to_owned()]));
}

#[test]
fn a_file_comes_in_pieces_and_counts_once_somebody_agrees() {
    let list = list("files-in");
    let content = "max\n".repeat(40_000);
    let content = content.as_bytes();
    let (first, second) = content.split_at(MOST_PIECE);
    let (second, third) = second.split_at(MOST_PIECE);
    assert_eq!(list.begin("1", "names.TXT", len(content)).unwrap().at, 0);
    let one = Bring::piece("1", 0, first.to_vec());
    assert_eq!(list.bring(one.clone()).unwrap().at, 65_536);
    #[cfg(unix)]
    for file in fs::read_dir(list.folder.join("files")).unwrap() {
        let of = file.unwrap().metadata().unwrap().permissions();
        // Nobody else on the machine reads it.
        assert_eq!(std::os::unix::fs::PermissionsExt::mode(&of) & 0o777, 0o600);
    }
    // The answer was lost, and one came too early: each says where to go on.
    assert_eq!(list.bring(one).unwrap().at, 65_536);
    let early = Bring::piece("1", 131_072, third.to_vec());
    assert_eq!(list.bring(early.clone()).unwrap().at, 65_536);
    // After the connection was lost.
    assert_eq!(
        list.begin("1", "names.TXT", len(content)).unwrap().at,
        65_536
    );
    let refused = list.bring(Bring::end("1", sum(content))).unwrap_err();
    assert!(refused.text.contains("missing"), "{refused}");
    assert!(list.press("early", "1").is_err());
    list.bring(Bring::piece("1", 65_536, second.to_vec()))
        .unwrap();
    assert_eq!(list.bring(early).unwrap().at, 160_000);
    for _ in 0..2 {
        let taken = list.bring(Bring::end("1", sum(content))).unwrap();
        let preview = taken.preview.unwrap();
        assert_eq!(
            (&*preview.text, preview.mark),
            ("40000 names", Some(Mark::Careful))
        );
    }
    assert_eq!((list.names().len(), list.on_disk()), (1, 1));
    for _ in 0..2 {
        let Outcome::Done { done, .. } = list.press("yes", "1").unwrap() else {
            panic!("not done");
        };
        assert_eq!(done.text.as_deref(), Some("There they are."));
    }
    assert_eq!((list.names().len(), list.on_disk()), (40_000, 0));
    // It is used up.
    assert_eq!(
        list.press("again", "1").unwrap_err().reason,
        Reason::NotFound
    );
}

#[test]
fn what_is_wrong_with_a_file_is_refused_and_leaves_nothing() {
    let list = list("files-hostile");
    for (name, bytes) in [
        ("names.exe", 1),
        ("names", 1),
        (".txt", 1),
        ("names.txt", 0),
        ("names.txt", (1 << 20) + 1),
        ("names.txt", u64::MAX),
        ("na\nmes.txt", 1),
        // Read from the right it would look like exe.txt.
        ("names\u{202e}txt.txt", 1),
        (&*("x".repeat(300) + ".txt"), 1),
    ] {
        let refused = list.begin("1", name, bytes).unwrap_err();
        assert_eq!(refused.reason, Reason::Invalid, "{name}");
    }
    assert!(list.begin(&"1".repeat(65), "names.txt", 1).is_err());
    let nowhere = Incoming::new("names", "fetch", "names.txt", 1);
    assert_eq!(
        list.bring(Bring::begin("1", nowhere)).unwrap_err().reason,
        Reason::NotFound
    );
    assert_eq!(list.on_disk(), 0);

    // More than was announced, in one piece or in several.
    list.begin("more", "names.txt", 3).unwrap();
    assert!(list.bring(Bring::piece("more", 0, vec![1; 4])).is_err());
    assert_eq!(list.on_disk(), 0);
    assert!(list.bring(Bring::piece("more", 0, vec![1])).is_err());
    list.begin("long", "names.txt", 1 << 20).unwrap();
    for wrong in [0, MOST_PIECE + 1] {
        assert!(list.bring(Bring::piece("long", 0, vec![1; wrong])).is_err());
    }
    list.bring(Bring::cancel("long")).unwrap();

    // Damaged on the way.
    list.begin("sum", "names.txt", 3).unwrap();
    list.bring(Bring::piece("sum", 0, b"max".to_vec())).unwrap();
    let refused = list.bring(Bring::end("sum", sum(b"may"))).unwrap_err();
    assert_eq!((refused.reason, list.on_disk()), (Reason::Invalid, 0));
    // Nothing of it can be agreed to.
    assert!(list.press("sum", "sum").is_err());

    // No text, though it says so; and one the plugin stumbles over.
    assert!(
        list.send("bytes", &[0xff, 0xfe, 0])
            .unwrap_err()
            .text
            .contains("understood")
    );
    let _ = catch_unwind(AssertUnwindSafe(|| list.send("bad", b"stumble")));
    let refused = list.bring(Bring::end("bad", sum(b"stumble"))).unwrap_err();
    assert_eq!((refused.reason, list.on_disk()), (Reason::Closed, 0));

    // What it can do says the plugin; and it can refuse in the end.
    let power = list.send("power", b"/op max").unwrap().preview.unwrap();
    assert_eq!(power.mark, Some(Mark::Power));
    list.bring(Bring::cancel("power")).unwrap();
    list.send("late", "\u{feff}".as_bytes()).unwrap();
    assert_eq!(
        list.press("late", "late").unwrap_err().reason,
        Reason::Conflict
    );
    let order = list.reader().order(Order::new("late")).unwrap();
    assert_eq!(order.end, Some(End::Refused));
    assert_eq!((list.on_disk(), list.names()), (0, vec!["ada".to_owned()]));

    // Only so many at once.
    let begun = (0..99).take_while(|id| list.begin(&id.to_string(), "a.txt", 1).is_ok());
    assert!((10..30).contains(&begun.count()));
}

#[test]
fn files_nobody_wants_any_more_are_deleted() {
    let list = list("files-old");
    list.send("old", b"max").unwrap();
    list.pages
        .files()
        .sweep(Instant::now() + Duration::from_mins(59));
    assert_eq!(list.on_disk(), 1);
    list.pages
        .files()
        .sweep(Instant::now() + Duration::from_mins(61));
    assert_eq!(list.on_disk(), 0);
    assert!(list.press("old", "old").is_err());

    // The plugin stops, and what a crash has left behind goes at the next start.
    list.send("stop", b"max").unwrap();
    let files = list.folder.join("files");
    drop(list.pages);
    assert!(!files.exists());
    let again = self::list("files-old-again");
    let files = again.folder.join("files");
    fs::create_dir_all(&files).unwrap();
    fs::write(files.join("0123-1.part"), "left").unwrap();
    fs::write(files.join("mine.txt"), "not ours").unwrap();
    again.send("new", b"max").unwrap();
    again.pages.files().clean();
    assert!(!files.join("0123-1.part").exists());
    assert_eq!(again.on_disk(), 2);
}

#[test]
fn a_file_goes_out_in_pieces() {
    let list = list("files-out");
    *list.names.lock().unwrap() = (0..30_000).map(|number| number.to_string()).collect();
    let reader = list.reader();
    let give = |request: Fetch| reader.export(request).map_err(refusal);
    assert!(give(Fetch::at("1", 0)).is_err());
    let nowhere = Outgoing::new("names", "bring");
    assert!(give(Fetch::begin("1", nowhere)).is_err());
    give(Fetch::begin("1", Outgoing::new("names", "fetch"))).unwrap();
    // It is as it was then, whatever happens meanwhile.
    list.names.lock().unwrap().clear();
    let mut content = Vec::new();
    let whole = loop {
        let given = give(Fetch::at("1", len(&content))).unwrap();
        let piece = given.piece.unwrap().0;
        if piece.is_empty() {
            break given.file.unwrap();
        }
        content.extend(piece);
    };
    assert_eq!((&*whole.name, whole.bytes), ("names.txt", len(&content)));
    assert_eq!(whole.checksum.to_uppercase(), sum(&content));
    assert_eq!(String::from_utf8_lossy(&content).lines().count(), 30_000);
    // The last answer was lost.
    let again = give(Fetch::at("1", 65_536)).unwrap().piece.unwrap().0;
    assert_eq!(again, content[65_536..131_072]);
    give(Fetch::cancel("1")).unwrap();
    assert_eq!(list.on_disk(), 0);
}

fn down(bounds: &Bounds, deepest: &AtomicUsize) -> Result<(), Refused> {
    bounds.deeper(|| {
        deepest.fetch_add(1, Ordering::Relaxed);
        down(bounds, deepest)
    })
}

#[test]
fn nothing_unpacks_without_end() {
    let bounds = Bounds::new(100).entries(3).depth(2);
    let mut small = Vec::new();
    bounds
        .read(&[1_u8; 60][..])
        .read_to_end(&mut small)
        .unwrap();
    // All that is in one archive counts together.
    assert!(
        bounds
            .read(&[1_u8; 60][..])
            .read_to_end(&mut small)
            .is_err()
    );
    let count = (0..9).take_while(|_| bounds.entry().is_ok()).count();
    assert_eq!(count, 3);
    let deepest = AtomicUsize::new(0);
    assert_eq!(down(&bounds, &deepest).unwrap_err().reason, Reason::Limit);
    assert_eq!(deepest.into_inner(), 2);
    assert_eq!(bounds.deeper(|| Ok(1)), Ok(1));
}

#[test]
fn a_name_leads_nowhere() {
    let long = "ü".repeat(300) + ".schem";
    for (typed, plain) in [
        ("prices.csv", Some("prices.csv")),
        ("Mein Schloss (2).schem", Some("Mein Schloss (2).schem")),
        ("/etc/passwd", Some("passwd")),
        ("..\\..\\server.jar", Some("server.jar")),
        ("a/..", None),
        ("...", None),
        ("", None),
        ("dir/", None),
        (".hidden", Some("hidden")),
        ("CON", None),
        ("aux.csv", None),
        ("Com1.tar.gz", None),
        ("com10.csv", Some("com10.csv")),
        ("a\u{0}b\n.csv", Some("ab.csv")),
        ("x\u{202e}vsc.exe", Some("xvsc.exe")),
        ("a.csv. .", Some("a.csv")),
        ("a:b.csv", Some("a_b.csv")),
        (&*long, Some(&*("ü".repeat(94) + ".schem"))),
    ] {
        assert_eq!(plain_name(typed).as_deref(), plain, "{typed:?}");
        if let Some(plain) = plain {
            assert_eq!(Path::new(plain).components().count(), 1);
            assert_eq!(plain_name(plain).as_deref(), Some(plain));
        }
    }
}
