//! Steps of `datalog.feature` over the fake Datalog of
//! `crystalworkshop_ext_sdk::testing` (the shared cases run through the hub
//! steps' check step).
use super::Sdk;
use super::datalog_cases::{RECORD, analect, book, own};
use crystalworkshop_ext_sdk::datalog::registry::Refusal;
use crystalworkshop_ext_sdk::datalog::{Book, Role};
use crystalworkshop_ext_sdk::testing::{FakeDatalog, Row, UNIT_B};
use cucumber::{given, then, when};

/// The fake Datalog of a scenario and the save bytes it started with.
pub struct DatalogWorld {
    pub game: FakeDatalog,
    pub save: Vec<u8>,
}

fn world(w: &mut Sdk) -> &mut DatalogWorld {
    w.datalog.as_mut().expect("a fake Datalog")
}

#[given(expr = "a FINAL FANTASY XIII Datalog with the Crucible's analect of {int} pages")]
fn crucible(w: &mut Sdk, pages: u8) {
    let game = FakeDatalog::new();
    game.add_record("atc_0920", 5, 1, 2);
    game.add_record(RECORD, 5, 14, u32::from(pages));
    let b: &'static Book = book("bdd.crucible", vec![analect(pages)]);
    assert_eq!(game.open_book(b).unwrap().role, Role::Owner);
    let save = game.save_bytes();
    w.datalog = Some(Box::new(DatalogWorld { game, save }));
}

#[given("the Datalog command is unlocked")]
fn command(w: &mut Sdk) {
    let d = world(w);
    d.game.unlock_command();
    d.save = d.game.save_bytes();
}

#[when(expr = "a script unlocks {string}")]
fn unlock(w: &mut Sdk, name: String) {
    world(w).game.script_set(&name, true);
}

#[when(expr = "a second unit registers its category {int} entry {string}")]
fn second(w: &mut Sdk, category: u8, record: String) {
    let d = world(w);
    let record: &'static str = Box::leak(record.into_boxed_str());
    d.game.add_record(record, u32::from(category), 0, 2);
    d.game.set_module(UNIT_B);
    let opened = d
        .game
        .open_book(book("bdd.second", vec![own(record, category, 0)]))
        .unwrap();
    assert_eq!((opened.role, opened.entries), (Role::Adopted, 1));
}

#[then(expr = "a third unit's category {int} entry {string} is refused")]
fn third(w: &mut Sdk, category: u8, record: String) {
    let d = world(w);
    let record: &'static str = Box::leak(record.into_boxed_str());
    d.game.set_module(0x3000_0000);
    let opened = d
        .game
        .open_book(book("bdd.third", vec![own(record, category, 1)]))
        .unwrap();
    assert_eq!(opened.refused, vec![(record, Refusal::Claimed(category))]);
}

#[then(regex = r#"^the "Datalog updated" notice was posted (\d+) times?$"#)]
fn notices(w: &mut Sdk, n: usize) {
    assert_eq!(world(w).game.log().notices, n);
}

#[then("the pause menu shows NEW")]
fn pause(w: &mut Sdk) {
    assert!(world(w).game.pause_new());
}

#[then(expr = "the Datalog lists category {int} with NEW")]
fn row(w: &mut Sdk, category: u32) {
    let rows = world(w).game.open_datalog();
    assert!(
        rows.contains(&Row {
            category,
            new: true
        }),
        "{rows:?}"
    );
}

#[then(expr = "entry {string} shows the pages {string}")]
fn pages(w: &mut Sdk, record: String, keys: String) {
    let want: Vec<&str> = keys.split(", ").collect();
    assert_eq!(world(w).game.read_entry(&record), want);
}

#[then("the save is unchanged")]
fn unchanged(w: &mut Sdk) {
    let d = world(w);
    assert_eq!(d.game.save_bytes(), d.save);
}
