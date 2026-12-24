use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::thread;

use super::*;
use crate::testing::folder;

const ANNA: u128 = 0x0123_4567_89ab_cdef_0123_4567_89ab_cdef;
const FILE: &str = "01234567-89ab-cdef-0123-456789abcdef.json";

/// What a plugin might keep, read by hand as `soulkit` has no serde.
#[derive(Clone, Debug, Default, PartialEq)]
struct Data {
    count: u64,
    homes: Vec<(String, u64)>,
}

impl Record for Data {
    const OLD: &'static [&'static str] = &["number"];

    fn read(json: &str) -> Result<Self, String> {
        let json: serde_json::Value = serde_json::from_str(json).map_err(|e| e.to_string())?;
        let count = json.get("count").or_else(|| json.get("number"));
        let homes = json.get("homes").and_then(|homes| homes.as_object());
        let homes = homes.into_iter().flatten();
        Ok(Self {
            count: count
                .map_or(Some(0), serde_json::Value::as_u64)
                .ok_or("no count")?,
            homes: homes
                .map(|(name, home)| Some((name.clone(), home.get("x")?.as_u64()?)))
                .collect::<Option<_>>()
                .ok_or("no home")?,
        })
    }

    fn write(&self) -> Result<String, String> {
        let homes = self.homes.iter();
        let homes: serde_json::Map<_, _> = homes
            .map(|(name, x)| (name.clone(), serde_json::json!({ "x": x })))
            .collect();
        Ok(serde_json::json!({ "count": self.count, "homes": homes }).to_string())
    }
}

fn records(folder: &Path) -> (Records<Data>, Receiver<Problem>) {
    let (sender, problems) = channel();
    let records = Records::new(folder.join("players"), move |problem| {
        sender.send(problem).unwrap();
    });
    (records, problems)
}

fn come(records: &Records<Data>, player: u128) {
    records.join(player);
    records.load(player).unwrap();
}

fn save(records: &Records<Data>) -> io::Result<()> {
    while records.save_next()? {}
    Ok(())
}

fn count(records: &Records<Data>, player: u128) -> Option<u64> {
    records.get(player).map(|data| data.count)
}

fn add(records: &Records<Data>, player: u128) -> Option<u64> {
    records.change(player, |data| {
        data.count += 1;
        data.count
    })
}

#[test]
fn a_record_comes_and_goes_with_its_player() {
    let folder = folder("records-come");
    let (records, _) = records(&folder);
    records.join(ANNA);
    assert_eq!((records.get(ANNA), add(&records, ANNA)), (None, None));
    records.load(ANNA).unwrap();
    assert_eq!(add(&records, ANNA), Some(1));
    save(&records).unwrap();
    assert!(folder.join("players").join(FILE).exists());
    assert_eq!(count(&records, ANNA), Some(1));

    // Back before it was saved.
    records.leave(ANNA);
    assert_eq!(add(&records, ANNA), Some(2));
    records.join(ANNA);
    save(&records).unwrap();
    assert_eq!(count(&records, ANNA), Some(2));

    records.leave(ANNA);
    save(&records).unwrap();
    assert_eq!((records.count(), records.is_due()), (0, false));
    come(&records, ANNA);
    assert_eq!(count(&records, ANNA), Some(2));
}

#[test]
fn a_player_without_changes_leaves_no_file() {
    let folder = folder("records-none");
    let (records, _) = records(&folder);
    come(&records, ANNA);
    // Left before the file was read.
    records.join(2);
    records.leave_all();
    save(&records).unwrap();
    records.load(2).unwrap();
    assert_eq!(*records.get_any(3).unwrap(), Data::default());
    assert_eq!(records.count(), 0);
    assert!(!folder.join("players").exists());
}

#[test]
fn a_player_who_is_not_in_the_game_is_changed_on_disk() {
    let (records, _) = records(&folder("records-absent"));
    for expected in 1..=3 {
        let now = records.change_any(ANNA, |data| {
            data.count += 1;
            data.count
        });
        assert_eq!(now.unwrap(), expected);
        assert_eq!((records.count(), records.is_due()), (0, false));
    }
    assert_eq!(records.get_any(ANNA).unwrap().count, 3);
    assert_eq!((records.get(ANNA), records.count()), (None, 0));

    // In the game it is the same record as for the tick, saved with the others.
    come(&records, ANNA);
    records.change_any(ANNA, |data| data.count += 1).unwrap();
    assert_eq!(count(&records, ANNA), Some(4));
    assert!(records.is_due());
}

#[test]
fn no_change_is_lost_when_all_happens_at_once() {
    const ROUNDS: u64 = 300;
    let (records, problems) = records(&folder("records-at-once"));
    let is_over = AtomicBool::new(false);
    let from_tick = thread::scope(|scope| {
        let absent = [0, 1, 2].map(|_| {
            scope.spawn(|| {
                for _ in 0..ROUNDS {
                    records.change_any(ANNA, |data| data.count += 1).unwrap();
                }
            })
        });
        let saving = scope.spawn(|| {
            while !is_over.load(Ordering::Relaxed) {
                records.save_next().unwrap();
            }
        });
        let tick = scope.spawn(|| {
            let mut done = 0;
            for round in 0..ROUNDS {
                records.join(ANNA);
                if round % 3 > 0 {
                    records.load(ANNA).unwrap();
                }
                done += u64::from(add(&records, ANNA).is_some());
                records.leave(ANNA);
                done += u64::from(add(&records, ANNA).is_some());
            }
            done
        });
        let done = tick.join().unwrap();
        for thread in absent {
            thread.join().unwrap();
        }
        is_over.store(true, Ordering::Relaxed);
        saving.join().unwrap();
        done
    });
    save(&records).unwrap();
    assert!(from_tick > 0);
    assert_eq!(records.count(), 0);
    assert_eq!(records.get_any(ANNA).unwrap().count, 3 * ROUNDS + from_tick);
    assert!(problems.try_recv().is_err());
}

#[test]
fn a_damaged_file_is_put_aside_and_told() {
    let folder = folder("records-damaged");
    let file = folder.join("players").join(FILE);
    let (records, problems) = records(&folder);
    let damaged: [&[u8]; 4] = [b"", b"{\"count\":", b"{\"count\":\"two\"}", b"\xff"];
    for (number, content) in damaged.into_iter().enumerate() {
        files::write(&file, content).unwrap();
        come(&records, ANNA);
        assert_eq!(add(&records, ANNA), Some(1));
        records.leave_all();
        save(&records).unwrap();
        let problem = problems.try_recv().unwrap();
        assert_eq!(problem.file, format!("players/{FILE}"));
        let more = if number == 0 {
            String::new()
        } else {
            format!("-{}", number + 1)
        };
        let aside = file.with_extension(format!("json.damaged{more}"));
        assert_eq!(fs::read(aside).unwrap(), content);
        assert_eq!(records.get_any(ANNA).unwrap().count, 1);
    }
}

#[test]
fn a_file_that_cannot_be_read_is_left_alone() {
    let folder = folder("records-unreadable");
    let file = folder.join("players").join(FILE);
    fs::create_dir_all(&file).unwrap();
    let (records, _) = records(&folder);
    records.join(ANNA);
    let error = records.load(ANNA).unwrap_err();
    assert!(error.to_string().contains(FILE), "{error}");
    assert_eq!(add(&records, ANNA), None);
    assert!(records.change_any(ANNA, |data| data.count = 9).is_err());

    // Readable again, and the next attempt finds it.
    fs::remove_dir(&file).unwrap();
    fs::write(&file, r#"{"count":5}"#).unwrap();
    records.change_any(ANNA, |data| data.count += 1).unwrap();
    assert_eq!(count(&records, ANNA), Some(6));
}

#[test]
fn what_cannot_be_written_waits_and_holds_up_nobody() {
    let folder = folder("records-unwritable");
    let (records, _) = records(&folder);
    let part = folder.join("players").join(format!("{FILE}.part"));
    fs::create_dir_all(&part).unwrap();
    for player in [ANNA, 1, u128::MAX] {
        come(&records, player);
        add(&records, player);
    }
    records.leave_all();
    let error = save(&records).unwrap_err();
    assert!(error.to_string().contains(FILE), "{error}");
    assert_eq!((records.count(), records.is_due()), (1, true));
    // Nobody is in the game, but the change is there.
    records.change_any(ANNA, |data| data.count += 1).unwrap();
    assert!(records.is_due());
    fs::remove_dir(&part).unwrap();
    save(&records).unwrap();
    assert_eq!((records.count(), records.is_due()), (0, false));
    assert_eq!(records.get_any(ANNA).unwrap().count, 2);
}

#[test]
fn files_that_cannot_be_written_do_not_fill_the_memory() {
    let folder = folder("records-bounded");
    let (records, _) = records(&folder);
    let most = MOST_ABSENT as u128;
    for player in 0..most {
        let part = format!("{}.json.part", uuid::write(player));
        fs::create_dir_all(folder.join("players").join(part)).unwrap();
        records.change_any(player, |data| data.count += 1).unwrap();
    }
    assert_eq!(records.count(), MOST_ABSENT);
    assert!(records.change_any(most, |data| data.count += 1).is_err());
    assert!(records.change_any(0, |data| data.count += 1).is_ok());
    // Players in the game do not count.
    records.join(5_000);
    assert_eq!(records.count(), MOST_ABSENT + 1);
}

#[test]
fn fields_of_a_later_version_stay() {
    let folder = folder("records-later");
    let file = folder.join("players").join(FILE);
    let later = r#"{"number":1,"mood":[1,{"a":null}],"homes":{
        "here":{"x":1,"y":{"z":2}},"there":{"x":2,"y":3}}}"#;
    files::write(&file, later.as_bytes()).unwrap();
    let (records, _) = records(&folder);
    records
        .change_any(ANNA, |data| {
            data.count += 1;
            data.homes.remove(1);
            data.homes.push(("new".to_owned(), 7));
        })
        .unwrap();
    let json = |text: &str| serde_json::from_str::<serde_json::Value>(text).unwrap();
    let saved = json(&fs::read_to_string(&file).unwrap());
    let expected = r#"{"count":2,"mood":[1,{"a":null}],"homes":{
        "here":{"x":1,"y":{"z":2}},"new":{"x":7}}}"#;
    assert_eq!(saved, json(expected));
    // And again after the next change.
    records.change_any(ANNA, |data| data.count = 2).unwrap();
    assert_eq!(json(&fs::read_to_string(&file).unwrap()), json(expected));
}
