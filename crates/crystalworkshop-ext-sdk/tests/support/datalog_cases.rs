// Shared Datalog cases: the unit tests (`src/datalog_tests.rs`, through
// `include!`) and the Cucumber steps (`tests/steps/datalog.rs`) run each one.
use crystalworkshop_ext_sdk::abi::{self, GAME_LR, GAME_XIII, GAME_XIII_2};
use crystalworkshop_ext_sdk::datalog::profiles::{self, call, save};
use crystalworkshop_ext_sdk::datalog::registry::{self, Answer, PageKey, Refusal, Section};
use crystalworkshop_ext_sdk::datalog::{
    self, Book, Category, Change, DatalogError, Entry, Role, SLOT_BYTES, SLOTS,
};
use crystalworkshop_ext_sdk::per_save::{Adapter, Body, fnv1a};
use crystalworkshop_ext_sdk::sites::Problem;
use crystalworkshop_ext_sdk::testing::{FakeDatalog, FakeHost, Row, UNIT_B, event};

pub const CASES: &[(&str, fn())] = &[
    ("registration_rules", registration_rules),
    ("refused_entries_are_logged", refused_entries_are_logged),
    ("unlock_lock_and_close", unlock_lock_and_close),
    (
        "decisions_answer_only_registered_entries",
        decisions_answer_only_registered_entries,
    ),
    ("page_names_parse_strictly", page_names_parse_strictly),
    (
        "the_adapter_keeps_state_per_slot",
        the_adapter_keeps_state_per_slot,
    ),
    (
        "retail_and_the_owners_patches_pass",
        retail_and_the_owners_patches_pass,
    ),
    ("foreign_bytes_fail_closed", foreign_bytes_fail_closed),
    ("other_games_are_unsupported", other_games_are_unsupported),
    (
        "pin_section_and_write_failures_write_nothing",
        pin_section_and_write_failures_write_nothing,
    ),
    (
        "a_mod_page_unlock_shows_new_and_the_notice",
        a_mod_page_unlock_shows_new_and_the_notice,
    ),
    ("two_units_share_the_patches", two_units_share_the_patches),
    (
        "a_second_claim_on_15_is_refused",
        a_second_claim_on_15_is_refused,
    ),
    ("pages_reveal_in_key_order", pages_reveal_in_key_order),
    (
        "loading_a_slot_restores_its_pages",
        loading_a_slot_restores_its_pages,
    ),
    ("a_new_game_clears", a_new_game_clears),
    (
        "debug_and_unregistered_names_stay_retail",
        debug_and_unregistered_names_stay_retail,
    ),
    (
        "category_8_never_lights_events",
        category_8_never_lights_events,
    ),
    ("reading_clears_new", reading_clears_new),
    (
        "a_missing_record_turns_its_entry_off",
        a_missing_record_turns_its_entry_off,
    ),
    (
        "native_unlocks_post_the_notice",
        native_unlocks_post_the_notice,
    ),
    (
        "shutdown_removes_the_units_entries",
        shutdown_removes_the_units_entries,
    ),
    ("errors_read_well", errors_read_well),
    (
        "without_the_unit_the_datalog_is_retail",
        without_the_unit_the_datalog_is_retail,
    ),
];

pub const RECORD: &str = "atc_1050";

pub fn book(unit: &'static str, entries: Vec<Entry>) -> &'static Book {
    Box::leak(Box::new(Book::new(
        unit,
        Box::leak(entries.into_boxed_slice()),
    )))
}

pub fn analect(pages: u8) -> Entry {
    Entry {
        record: RECORD,
        category: Category::Retail(5),
        clip: 14,
        pages,
    }
}

pub fn own(record: &'static str, category: u8, clip: u8) -> Entry {
    Entry {
        record,
        category: Category::Own(category),
        clip,
        pages: 2,
    }
}

/// A process with the Crucible's analect registered (5 pages).
pub fn crucible() -> (FakeDatalog, &'static Book) {
    let game = FakeDatalog::new();
    game.add_record("atc_0920", 5, 1, 2);
    game.add_record(RECORD, 5, 14, 5);
    let b = book("test.crucible", vec![analect(5)]);
    let opened = game.open_book(b).unwrap();
    assert_eq!((opened.role, opened.entries), (Role::Owner, 1));
    (game, b)
}

fn table() -> &'static Section {
    Box::leak(Box::new(Section::new()))
}

pub fn registration_rules() {
    let s = table();
    let mut t = s.lock();
    let reg = |t: &mut registry::Table, m, name, c, own, clip, pages| {
        t.register(m, name, c, own, clip, pages)
    };
    assert_eq!(reg(&mut t, 1, RECORD, 5, false, 14, 5), Ok(0));
    for c in [7, 14, 8, 15] {
        assert_eq!(
            reg(&mut t, 1, "x", c, false, 60, 1),
            Err(Refusal::Category(c))
        );
    }
    assert_eq!(
        reg(&mut t, 1, "x", 5, true, 60, 1),
        Err(Refusal::Category(5))
    );
    assert_eq!(reg(&mut t, 1, "x", 5, false, 64, 1), Err(Refusal::Clip(64)));
    assert_eq!(
        reg(&mut t, 1, "x", 5, false, 13, 1),
        Err(Refusal::Clip(13)),
        "retail max"
    );
    assert_eq!(
        reg(&mut t, 1, "x", 8, true, 18, 1),
        Err(Refusal::Clip(18)),
        "category 7's spill"
    );
    assert_eq!(
        reg(&mut t, 1, "y", 5, false, 14, 1),
        Err(Refusal::Taken),
        "pair"
    );
    assert_eq!(
        reg(&mut t, 2, RECORD, 6, false, 50, 1),
        Err(Refusal::Taken),
        "name"
    );
    assert_eq!(
        reg(&mut t, 1, "abcdefghijklmn", 5, false, 20, 1),
        Err(Refusal::Name)
    );
    assert_eq!(reg(&mut t, 1, "", 5, false, 20, 1), Err(Refusal::Name));
    assert_eq!(reg(&mut t, 1, "a#2", 5, false, 20, 1), Err(Refusal::Name));
    assert_eq!(
        reg(&mut t, 1, "z", 5, false, 20, 11),
        Err(Refusal::Pages(11))
    );
    assert_eq!(reg(&mut t, 1, "z", 5, false, 20, 0), Err(Refusal::Pages(0)));
    assert_eq!(reg(&mut t, 1, "abcdefghijklm", 15, true, 0, 10), Ok(1));
    assert_eq!(
        reg(&mut t, 2, "b15", 15, true, 1, 1),
        Err(Refusal::Claimed(15))
    );
    assert_eq!(
        reg(&mut t, 1, "a15", 15, true, 1, 1),
        Ok(2),
        "the claimant adds more"
    );
    assert_eq!((t.claim_of(15), t.claim_of(9), t.claim_of(3)), (1, 0, 0));
    // A category never holds more than 64 entries: the clip index is the
    // bound (9 has no retail entry: clips 0..=63, the 65th is clip 64).
    for k in 0..64u8 {
        let name: &'static str = Box::leak(format!("f{k}").into_boxed_str());
        assert_eq!(reg(&mut t, 3, name, 9, true, k, 1).map(|_| ()), Ok(()));
    }
    assert_eq!(
        reg(&mut t, 3, "f64", 9, true, 64, 1),
        Err(Refusal::Clip(64))
    );
    // The table itself is full at 128 records.
    let mut k = 0u8;
    let mut cat = [0u8, 1, 2, 3, 4, 6, 10, 11, 12, 13].into_iter().cycle();
    while t.records.iter().any(|r| r.module == 0) {
        let c = cat.next().unwrap();
        let name: &'static str = Box::leak(format!("g{k}").into_boxed_str());
        let _ = reg(&mut t, 4, name, c, false, 50 + k % 13, 1);
        k = k.wrapping_add(1);
    }
    assert_eq!(reg(&mut t, 4, "over", 6, false, 63, 1), Err(Refusal::Full));
    assert_eq!(t.remove(3), 64);
    assert_eq!(t.remove(0), 0);
}

pub fn refused_entries_are_logged() {
    let game = FakeDatalog::new();
    let b = book(
        "test.refused",
        vec![
            analect(5),
            Entry {
                record: "atc_bad",
                category: Category::Retail(7),
                clip: 90,
                pages: 1,
            },
        ],
    );
    let opened = game.open_book(b).unwrap();
    assert_eq!(opened.entries, 1);
    assert_eq!(opened.refused, vec![("atc_bad", Refusal::Category(7))]);
    assert!(FakeHost::logged(
        "entry atc_bad refused: category 7 cannot take mod entries"
    ));
    assert!(FakeHost::logged(
        "test.refused: patched (owner), 1 entries, 1 refused"
    ));
    assert_eq!(game.open_book(b), Err(DatalogError::AlreadyOpen));
}

pub fn unlock_lock_and_close() {
    let unopened = book("test.unopened", vec![analect(5)]);
    assert_eq!(unopened.unlock(RECORD, 1), Err(DatalogError::NotOpen));
    assert_eq!(unopened.pages(RECORD), None);
    assert_eq!(unopened.shutdown(), 0);
    let (game, b) = crucible();
    let before = game.save_bytes();
    assert_eq!(b.unlock(RECORD, 2), Ok(Change::Changed));
    assert_eq!(b.unlock(RECORD, 2), Ok(Change::Unchanged));
    assert_eq!(b.pages(RECORD), Some(0b10));
    assert_eq!(b.is_read(RECORD), Some(false));
    game.read_entry(RECORD);
    assert_eq!(b.is_read(RECORD), Some(true));
    assert_eq!(b.unlock(RECORD, 4), Ok(Change::Changed));
    assert_eq!(b.is_read(RECORD), Some(false), "a new page shows NEW again");
    assert_eq!(b.lock(RECORD, 2), Ok(Change::Changed));
    assert_eq!(b.lock(RECORD, 2), Ok(Change::Unchanged));
    assert_eq!(b.lock(RECORD, 4), Ok(Change::Changed));
    assert_eq!(b.pages(RECORD), Some(0), "the last page locked: closed");
    assert_eq!(game.entries(5), vec![]);
    b.unlock(RECORD, 1).unwrap();
    b.unlock(RECORD, 5).unwrap();
    assert_eq!(b.close(RECORD), Ok(Change::Changed));
    assert_eq!(b.close(RECORD), Ok(Change::Unchanged));
    assert_eq!(b.pages(RECORD), Some(0));
    assert_eq!(b.unlock(RECORD, 0), Err(DatalogError::Page(0)));
    assert_eq!(b.unlock(RECORD, 6), Err(DatalogError::Page(6)));
    assert_eq!(b.lock(RECORD, 6), Err(DatalogError::Page(6)));
    assert_eq!(b.unlock("atc_0920", 1), Err(DatalogError::Unknown));
    assert_eq!(b.is_read("nope"), None);
    assert_eq!(game.save_bytes(), before, "no save write");
}

pub fn decisions_answer_only_registered_entries() {
    let s = table();
    let mut t = s.lock();
    t.register(1, "e5", 5, false, 14, 5).unwrap();
    t.register(1, "e15", 15, true, 3, 2).unwrap();
    t.register(1, "e9", 9, true, 3, 1).unwrap();
    t.register(1, "e8", 8, true, 30, 1).unwrap();
    // is_open, with the game's carry: (4, 78) is (5, 14).
    assert_eq!(t.is_open(5, 14), Some(false));
    assert_eq!(t.open_write(4, 78, true), Some(1), "a new unlock");
    assert_eq!(t.open_write(5, 14, true), Some(0), "page 1 already open");
    assert_eq!(t.is_open(4, 78), Some(true));
    assert_eq!(t.is_open(5, 13), None);
    assert_eq!(t.open_write(5, 13, true), None);
    // Read writes: inside the read masks and registered, else retail.
    const S: usize = 0x5000_0000;
    let read = |c: usize| S + save::READ + c * save::GROUP;
    assert!(t.read_write(S, read(5), 14, 1));
    assert_eq!(t.entry_new(5, 14, 1), 0);
    assert!(t.read_write(S, read(5), 14, 0));
    assert_eq!(t.entry_new(5, 14, 0), 1);
    assert!(!t.read_write(S, read(5), 13, 1), "unregistered clip");
    assert!(!t.read_write(S, read(5) + 4, 14, 1), "not a group start");
    assert!(!t.read_write(S, read(16), 14, 1), "past the masks");
    assert!(!t.read_write(S, S + 8, 14, 1), "below the masks");
    assert_eq!(t.entry_new(5, 13, 7), 7, "the game's own badge");
    // Rows.
    let open = |c: usize| S + save::OPEN + c * save::GROUP;
    let exists = |c: usize| S + save::EXISTS + c * save::GROUP;
    assert_eq!(t.row(S, open(5), save::OPEN), Answer::OrRetail(true));
    assert_eq!(t.row(S, open(6), save::OPEN), Answer::OrRetail(false));
    assert_eq!(t.row(S, open(15), save::OPEN), Answer::Is(false));
    assert_eq!(t.row(S, open(5) + 1, save::OPEN), Answer::Retail);
    assert_eq!(
        t.row(S, exists(15), save::EXISTS),
        Answer::Is(true),
        "debug: registered"
    );
    assert_eq!(t.row(S, exists(5), save::EXISTS), Answer::Retail);
    // Category and pause NEW.
    assert_eq!(t.category_new(5), Answer::OrRetail(true));
    assert_eq!(t.category_new(7), Answer::OrRetail(false));
    assert_eq!(t.category_new(8), Answer::Is(false));
    assert_eq!(t.category_new(16), Answer::Retail);
    assert!(!t.pause_new());
    let e15 = t.find_name(b"e15").unwrap();
    t.unlock(e15, 2);
    assert!(t.pause_new());
    assert_eq!(t.category_new(15), Answer::Is(true));
    assert_eq!(t.row(S, open(15), save::OPEN), Answer::Is(true));
    let e8 = t.find_name(b"e8").unwrap();
    t.unlock(e8, 1);
    t.records[e15].flags |= registry::READ;
    assert!(!t.pause_new(), "8 is the retail loop's");
    // Page keys: pages 1, 3, 5 of 5 unlocked → keys p0, p2, p4, then none.
    let e5 = t.find(5, 14).unwrap();
    t.records[e5].mask = 0b10101;
    let keys: Vec<PageKey> = (1..=4).map(|p| t.page_key(5, 14, p)).collect();
    assert_eq!(
        keys,
        [
            PageKey::Page(1),
            PageKey::Page(3),
            PageKey::Page(5),
            PageKey::Missing
        ]
    );
    assert_eq!(t.page_key(5, 13, 2), PageKey::Retail);
    // By name.
    assert_eq!(t.set_by_name(b"e5#2", true), Some(1));
    assert_eq!(t.set_by_name(b"e5#2", true), Some(0));
    assert_eq!(t.get_by_name(b"e5#2"), Some(1));
    assert_eq!(t.set_by_name(b"e5#2", false), Some(0));
    assert_eq!(t.get_by_name(b"e5#2"), Some(0));
    assert_eq!(
        t.set_by_name(b"e5#6", true),
        Some(0),
        "past the entry's pages"
    );
    assert_eq!(t.get_by_name(b"e5#6"), Some(0));
    assert_eq!(
        t.set_by_name(b"e5", true),
        None,
        "plain names are the game's"
    );
    assert_eq!(
        t.set_by_name(b"zz#1", true),
        None,
        "unregistered: the game's"
    );
    assert_eq!(t.get_by_name(b"zz#1"), None);
    assert_eq!(registry::normalize(7, 82), (8, 18));
    assert!(registry::served(15) && !registry::served(5));
    assert_eq!(registry::group(S, S, save::READ), None);
    assert_eq!(
        t.resolve(&|_| Some((5, 14)), &mut |_, _| {}),
        3,
        "all but e5 differ"
    );
    assert_eq!(t.resolve(&|_| None, &mut |_, _| panic!("once")), 0);
}

pub fn without_the_unit_the_datalog_is_retail() {
    let game = FakeDatalog::default();
    assert!(game.host().context() as usize != 0);
    game.add_record("atc_0920", 5, 1, 2);
    game.add_record(RECORD, 5, 14, 5);
    game.unlock_command();
    // A script that asks for a mod page without the unit: 0, nothing written.
    let before = game.save_bytes();
    assert_eq!(game.script_set("atc_1050#2", true), 0);
    assert_eq!(game.script_get("atc_1050#2"), 0);
    assert_eq!(game.save_bytes(), before);
    assert_eq!(game.open_datalog(), vec![]);
    assert!(!game.pause_new());
    // The retail entry opens through the game's own code.
    assert_eq!(game.script_set("atc_0920", true), 1);
    assert_eq!(game.log().notices, 1);
    assert_eq!(game.script_get("atc_0920"), 1);
    let rows = game.open_datalog();
    assert_eq!(
        rows,
        vec![Row {
            category: 5,
            new: true
        }]
    );
    assert!(game.pause_new());
    assert_eq!(game.entries(5), vec![("atc_0920".to_string(), true)]);
    assert_eq!(game.read_entry("atc_0920"), ["$atc_0920p0", "$atc_0920p1"]);
    assert_eq!(
        game.refresh(&rows),
        vec![Row {
            category: 5,
            new: false
        }]
    );
    game.mark_viewed("atc_0920", true);
    game.set_debug(true);
    assert_eq!(game.entries(5), vec![], "the debug masks are empty");
    assert!(game.log().sdk.is_empty(), "every call was the game's");
    assert!(game.retail());
}

pub fn page_names_parse_strictly() {
    assert_eq!(
        registry::page_name(b"atc_1050#2"),
        Some((&b"atc_1050"[..], 2))
    );
    assert_eq!(
        registry::page_name(b"atc_1050#10"),
        Some((&b"atc_1050"[..], 10))
    );
    for bad in [
        &b"atc_1050#0"[..],
        b"atc_1050#11",
        b"atc_1050#01",
        b"x#",
        b"atc_1050#",
        b"#1",
        b"atc_1050",
        b"abcdefghijklmn#1",
    ] {
        assert_eq!(
            registry::page_name(bad),
            None,
            "{}",
            String::from_utf8_lossy(bad)
        );
    }
    assert!(registry::valid_name("atc_1050"));
    assert!(!registry::valid_name("a b"));
}

pub fn the_adapter_keeps_state_per_slot() {
    let (game, b) = crucible();
    assert_eq!((b.version(), b.payload_bytes()), (1, SLOTS * SLOT_BYTES));
    let more = book("test.more", vec![analect(5), own("atc_9001", 9, 0)]);
    assert_eq!(
        more.layout_hash(),
        b.layout_hash(),
        "the layout hash ignores the entries"
    );
    assert_eq!(b.layout_hash(), datalog::layout_hash());
    b.unlock(RECORD, 3).unwrap();
    game.read_entry(RECORD);
    let body = b.capture();
    assert!(body.enabled);
    let hash = fnv1a(RECORD.as_bytes()).to_le_bytes();
    assert_eq!(
        &body.payload[..8],
        &[hash[0], hash[1], hash[2], hash[3], 0b100, 0, 1, 0]
    );
    b.restore(None);
    assert_eq!((b.pages(RECORD), b.is_read(RECORD)), (Some(0), Some(false)));
    b.restore(Some(&body));
    assert_eq!(
        (b.pages(RECORD), b.is_read(RECORD)),
        (Some(0b100), Some(true))
    );
    // An entry the unit no longer has is carried along untouched.
    let mut stale = body.clone();
    stale.payload[8..16].copy_from_slice(&[1, 2, 3, 4, 0b11, 0, 0, 0]);
    stale.payload[4] = 0xff; // pages past the entry's are dropped
    b.restore(Some(&stale));
    assert_eq!(b.pages(RECORD), Some(0b11111));
    let again = b.capture();
    assert_eq!(&again.payload[8..16], &[1, 2, 3, 4, 0b11, 0, 0, 0]);
    b.new_game();
    assert_eq!(b.pages(RECORD), Some(0));
    assert_eq!(
        &b.capture().payload[8..16],
        &[0; 8],
        "a new game forgets the carry"
    );
    b.restore(Some(&Body {
        enabled: true,
        payload: vec![1, 2, 3],
    }));
    assert_eq!(
        b.pages(RECORD),
        Some(0),
        "a payload of another size is no state"
    );
    // A book that never opened captures nothing.
    let idle = book("test.idle", vec![analect(5)]);
    assert_eq!(idle.capture().payload, vec![0; SLOTS * SLOT_BYTES]);
    idle.restore(Some(&body));
    assert_eq!(idle.on_event(&event(abi::LOADED, Some(1), None, 1)), 0);
}

pub fn retail_and_the_owners_patches_pass() {
    let (game, _) = crucible();
    assert!(!game.retail());
    let t = game.section().lock();
    assert_eq!(t.order, registry::ORDER);
    assert_eq!(t.detours[0], 0x1000_0100);
    drop(t);
    game.set_module(UNIT_B);
    let b = book("test.second", vec![own("atc_9001", 15, 0)]);
    let opened = game.open_book(b).unwrap();
    assert_eq!((opened.role, opened.entries), (Role::Adopted, 1));
    assert_eq!(
        game.section().lock().detours[0],
        0x1000_0100,
        "the owner's redirects stay"
    );
    assert!(FakeHost::logged("test.second: joined the owner's patches"));
    // The owner opening another book of its own stays the owner.
    game.set_module(crystalworkshop_ext_sdk::testing::UNIT_A);
    let third = book("test.third", vec![own("atc_9002", 9, 0)]);
    assert_eq!(game.open_book(third).unwrap().role, Role::Owner);
}

pub fn foreign_bytes_fail_closed() {
    // A foreign call at a patch site before any owner.
    let game = FakeDatalog::new();
    let at = profiles::XIII_STEAM.calls[call::ROW_VISIBLE].rva;
    game.code().put(at, &[0xe8, 1, 2, 3, 4]);
    let b = book("test.foreign", vec![analect(5)]);
    assert_eq!(
        game.open_book(b),
        Err(DatalogError::Site {
            name: "row.visible",
            rva: at,
            problem: Problem::Bytes
        })
    );
    assert!(game.retail_except(at));
    assert!(FakeHost::logged("not installed"));
    // Another build: an identity byte differs.
    let game = FakeDatalog::new();
    game.code().put(0x118, &[0, 0, 0, 0]);
    assert!(matches!(
        game.open_book(book("test.build", vec![analect(5)])),
        Err(DatalogError::Site { .. })
    ));
    // A global load against another base.
    let game = FakeDatalog::new();
    game.code().put(0x0055_9c39, &[0, 0, 0, 0]);
    assert!(matches!(
        game.open_book(book("test.ptr", vec![analect(5)])),
        Err(DatalogError::Site {
            problem: Problem::Bytes,
            ..
        })
    ));
    let game = FakeDatalog::new();
    game.code().remove(0x0055_9c38, 1);
    assert!(matches!(
        game.open_book(book("test.ptr2", vec![analect(5)])),
        Err(DatalogError::Site {
            problem: Problem::OutsideImage,
            ..
        })
    ));
    // After an owner: a site that changed since fails the second unit.
    let (game, _) = crucible();
    game.set_module(UNIT_B);
    game.code().put(profiles::XIII_STEAM.bytes[1].rva, &[0x09]);
    assert!(matches!(
        game.open_book(book("test.late", vec![own("x15", 15, 0)])),
        Err(DatalogError::Site {
            name: "rows.skip",
            ..
        })
    ));
    let (game, _) = crucible();
    game.set_module(UNIT_B);
    game.code().remove(profiles::XIII_STEAM.order.rva, 4);
    assert!(matches!(
        game.open_book(book("test.gone", vec![own("x15", 15, 0)])),
        Err(DatalogError::Site {
            problem: Problem::OutsideImage,
            ..
        })
    ));
}

pub fn other_games_are_unsupported() {
    assert!(profiles::profile(GAME_XIII).is_some());
    for g in [GAME_XIII_2, GAME_LR, 9] {
        assert_eq!(profiles::profile(g), None);
    }
    let game = FakeDatalog::new();
    let mut host = FakeHost::new(GAME_LR);
    let b = book("test.lr", vec![analect(5)]);
    let _ = &mut host;
    let opening = crystalworkshop_ext_sdk::per_save::Opening {
        tag: crystalworkshop_ext_sdk::log::Tag::new("t", "1"),
        log: |_, _| {},
        on_save: |_| 0,
        default_slots: 1,
        subject: "x",
        plural: false,
    };
    let mut out = Ok(None);
    unsafe {
        crystalworkshop_ext_sdk::unit::run_init(host.context(), |init| {
            out = b.open_in(init, &opening).map(Some);
            Ok(())
        })
    };
    assert_eq!(out, Err(DatalogError::Unsupported(GAME_LR)));
    assert!(game.retail());
    // Off the game, without a fake process: nothing to patch.
    drop(game);
    let host = FakeHost::new(GAME_XIII);
    let alone = book("test.alone", vec![analect(5)]);
    let mut out = Ok(None);
    unsafe {
        crystalworkshop_ext_sdk::unit::run_init(host.context(), |init| {
            out = alone.open_in(init, &opening).map(Some);
            Ok(())
        })
    };
    #[cfg(not(all(windows, target_arch = "x86")))]
    assert_eq!(out, Err(DatalogError::NotNative));
    // In a 32-bit Windows process the live game is asked: not this build.
    #[cfg(all(windows, target_arch = "x86"))]
    assert!(matches!(out, Err(DatalogError::Site { .. })), "{out:?}");
}

pub fn pin_section_and_write_failures_write_nothing() {
    let game = FakeDatalog::new();
    game.fail_pin(true);
    assert_eq!(
        game.open_book(book("test.pin", vec![analect(5)])),
        Err(DatalogError::Pin)
    );
    assert!(game.retail());
    game.fail_pin(false);
    game.fail_section(true);
    assert_eq!(
        game.open_book(book("test.section", vec![analect(5)])),
        Err(DatalogError::Section(
            crystalworkshop_ext_sdk::shared::SectionError::Section
        ))
    );
    game.fail_section(false);
    game.code().fail_write(game.code().writes() + 3);
    assert!(matches!(
        game.open_book(book("test.write", vec![analect(5)])),
        Err(DatalogError::Patch {
            name: "read.detail",
            ..
        })
    ));
    assert!(game.retail(), "the written patches were put back");
    assert_eq!(game.section().lock().owner, 0);
    // An adopting unit that cannot be pinned registers nothing.
    let (game, _) = crucible();
    game.set_module(UNIT_B);
    game.fail_pin(true);
    assert_eq!(
        game.open_book(book("test.pin2", vec![own("x15", 15, 0)])),
        Err(DatalogError::Pin)
    );
    assert_eq!(game.section().lock().claim_of(15), 0);
    // A section of another game is refused.
    let game = FakeDatalog::new();
    game.section().lock().header.game = GAME_LR;
    game.section().lock().header.magic = registry::MAGIC;
    assert!(matches!(
        game.open_book(book("test.game", vec![analect(5)])),
        Err(DatalogError::Section(_))
    ));
}

pub fn a_mod_page_unlock_shows_new_and_the_notice() {
    let (game, _) = crucible();
    game.unlock_command();
    game.seed(save::OPEN, 5, 1, true);
    game.seed(save::READ, 5, 1, true);
    let before = game.save_bytes();
    assert!(!game.pause_new());
    assert_eq!(
        game.open_datalog(),
        vec![Row {
            category: 5,
            new: false
        }]
    );
    assert_eq!(game.script_set("atc_1050#3", true), 1);
    assert_eq!(game.log().notices, 1);
    assert_eq!(game.script_set("atc_1050#3", true), 0, "already unlocked");
    assert_eq!(game.log().notices, 1);
    assert_eq!(game.script_get("atc_1050#3"), 1);
    assert_eq!(game.script_get("atc_1050#2"), 0);
    assert_eq!(
        game.script_get("atc_1050"),
        1,
        "the plain name asks the open state"
    );
    assert!(game.pause_new());
    assert_eq!(
        game.open_datalog(),
        vec![Row {
            category: 5,
            new: true
        }]
    );
    assert_eq!(
        game.entries(5),
        vec![("atc_0920".to_string(), false), (RECORD.to_string(), true)]
    );
    assert_eq!(game.read_entry(RECORD), ["$atc_1050p2"]);
    assert_eq!(game.save_bytes(), before, "the save is unchanged");
}

pub fn two_units_share_the_patches() {
    let (game, a) = crucible();
    game.add_record("atc_9001", 15, 0, 2);
    game.set_module(UNIT_B);
    let b = book("test.b", vec![own("atc_9001", 15, 0)]);
    assert_eq!(game.open_book(b).unwrap().role, Role::Adopted);
    a.unlock(RECORD, 1).unwrap();
    b.unlock("atc_9001", 2).unwrap();
    assert_eq!(
        b.unlock(RECORD, 1),
        Err(DatalogError::Unknown),
        "a's entry is not b's"
    );
    let rows = game.open_datalog();
    assert_eq!(
        rows,
        vec![
            Row {
                category: 5,
                new: true
            },
            Row {
                category: 15,
                new: true
            }
        ]
    );
    assert_eq!(game.read_entry("atc_9001"), ["$atc_9001p1"]);
    assert_eq!(
        game.refresh(&rows),
        vec![
            Row {
                category: 5,
                new: true
            },
            Row {
                category: 15,
                new: false
            }
        ]
    );
    assert_eq!(game.log().pins, 2);
}

pub fn a_second_claim_on_15_is_refused() {
    let game = FakeDatalog::new();
    let a = book("test.a15", vec![own("atc_9001", 15, 0)]);
    game.open_book(a).unwrap();
    game.set_module(UNIT_B);
    let b = book(
        "test.b15",
        vec![own("atc_9002", 15, 1), own("atc_9003", 9, 0)],
    );
    let opened = game.open_book(b).unwrap();
    assert_eq!(opened.refused, vec![("atc_9002", Refusal::Claimed(15))]);
    assert_eq!(opened.entries, 1, "its category 9 entry is in");
    assert_eq!(
        game.script_set("atc_9002#1", true),
        0,
        "no such entry: nothing happens"
    );
    let t = game.section().lock();
    assert_eq!(
        (t.claim_of(15), t.claim_of(9)),
        (crystalworkshop_ext_sdk::testing::UNIT_A, UNIT_B)
    );
}

pub fn pages_reveal_in_key_order() {
    let (game, _) = crucible();
    for trial in ["atc_1050#3", "atc_1050#1", "atc_1050#4", "atc_1050#2"] {
        assert_eq!(game.script_set(trial, true), 1);
    }
    assert_eq!(
        game.read_entry(RECORD),
        ["$atc_1050p0", "$atc_1050p1", "$atc_1050p2", "$atc_1050p3"]
    );
    game.script_set("atc_1050#5", true);
    assert_eq!(game.read_entry(RECORD).len(), 5);
    game.script_set("atc_1050#2", false);
    assert_eq!(
        game.read_entry(RECORD),
        ["$atc_1050p0", "$atc_1050p2", "$atc_1050p3", "$atc_1050p4"]
    );
}

const P: [u8; 32] = [7; 32];

fn send(b: &Book, kind: u32, slot: Option<u32>, op: u64) -> i32 {
    b.on_event(&event(kind, slot, Some(P), op))
}

pub fn loading_a_slot_restores_its_pages() {
    let (_game, b) = crucible();
    b.unlock(RECORD, 4).unwrap();
    assert_eq!(send(b, abi::SAVE_BEGIN, Some(1), 1), 0);
    assert_eq!(send(b, abi::SAVED, Some(1), 1), 0);
    b.unlock(RECORD, 2).unwrap();
    send(b, abi::SAVE_BEGIN, Some(2), 2);
    send(b, abi::SAVED, Some(2), 2);
    send(b, abi::LOADED, Some(1), 3);
    assert_eq!(b.pages(RECORD), Some(0b1000));
    send(b, abi::LOADED, Some(3), 4);
    assert_eq!(b.pages(RECORD), Some(0), "a slot never saved: nothing");
    send(b, abi::LOADED, Some(2), 5);
    assert_eq!(b.pages(RECORD), Some(0b1010));
    assert!(
        b.store()
            .unwrap()
            .region_id()
            .unwrap()
            .ends_with(".datalog.per_save")
    );
    assert_eq!(
        b.store().unwrap().region_id().unwrap(),
        "test.crucible.datalog.per_save"
    );
}

pub fn a_new_game_clears() {
    let (game, b) = crucible();
    b.unlock(RECORD, 1).unwrap();
    send(b, abi::NEW_GAME, None, 1);
    assert_eq!(b.pages(RECORD), Some(0));
    assert_eq!(game.entries(5), vec![]);
}

pub fn debug_and_unregistered_names_stay_retail() {
    let (game, _) = crucible();
    // An unregistered page name: the game finds no record, writes nothing.
    let before = game.save_bytes();
    assert_eq!(game.script_set("atc_0920#1", true), 0);
    assert_eq!(game.script_set("nothing#1", true), 0);
    assert_eq!(game.save_bytes(), before);
    // A retail record still opens through the game's own code.
    assert_eq!(game.script_set("atc_0920", true), 1);
    assert_ne!(game.save_bytes(), before, "retail writes its own save bits");
    assert_eq!(game.script_set_pair(5, 1, false), 0);
    // The debug path: retail rows from the exists masks.
    game.set_debug(true);
    game.seed(save::EXISTS, 6, 3, true);
    let rows = game.open_datalog();
    assert_eq!(rows.iter().map(|r| r.category).collect::<Vec<_>>(), vec![6]);
    game.set_debug(false);
    assert!(
        game.log().sdk.contains(&call::ROW_VISIBLE_DEBUG),
        "asked, answered retail"
    );
}

pub fn category_8_never_lights_events() {
    let game = FakeDatalog::new();
    game.add_record("atc_9008", 8, 30, 2);
    let b = book("test.e8", vec![own("atc_9008", 8, 30)]);
    game.open_book(b).unwrap();
    // A chapter past 63 (category 7, clip 70) lives in group 8's bits.
    game.seed(save::OPEN, 7, 1, true);
    game.seed(save::READ, 7, 1, true);
    game.seed(save::OPEN, 7, 70, true);
    game.seed(save::READ, 7, 70, true);
    b.unlock("atc_9008", 1).unwrap();
    let rows = game.open_datalog();
    assert_eq!(
        rows,
        vec![
            Row {
                category: 7,
                new: false
            },
            Row {
                category: 8,
                new: true
            }
        ]
    );
    assert!(game.pause_new(), "the retail loop asks 8: the SDK answers");
    game.read_entry("atc_9008");
    assert_eq!(
        game.open_datalog(),
        vec![
            Row {
                category: 7,
                new: false
            },
            Row {
                category: 8,
                new: false
            }
        ]
    );
    // The chapter's own NEW still reaches Events through the retail carry.
    game.seed(save::READ, 7, 70, false);
    assert_eq!(
        game.open_datalog()[0],
        Row {
            category: 7,
            new: true
        }
    );
}

pub fn reading_clears_new() {
    let (game, b) = crucible();
    b.unlock(RECORD, 1).unwrap();
    assert_eq!(game.entries(5), vec![(RECORD.to_string(), true)]);
    game.mark_viewed(RECORD, true);
    assert_eq!(game.entries(5), vec![(RECORD.to_string(), false)]);
    b.unlock(RECORD, 2).unwrap();
    game.mark_viewed(RECORD, false);
    assert_eq!(b.is_read(RECORD), Some(true));
    let before = game.save_bytes();
    game.mark_viewed("atc_0920", false);
    assert_ne!(
        game.save_bytes(),
        before,
        "a retail entry's read bit is the game's"
    );
}

pub fn a_missing_record_turns_its_entry_off() {
    let game = FakeDatalog::new();
    game.add_record("atc_9005", 6, 50, 1);
    let b = book(
        "test.off",
        vec![
            analect(5),
            Entry {
                record: "atc_9005",
                category: Category::Retail(6),
                clip: 51,
                pages: 1,
            },
        ],
    );
    game.open_book(b).unwrap();
    b.unlock(RECORD, 1).unwrap();
    assert_eq!(
        game.open_datalog(),
        vec![],
        "the first opening checks the records"
    );
    assert!(FakeHost::logged(
        "entry atc_1050 is off: the game has no such record"
    ));
    assert!(FakeHost::logged(
        "entry atc_9005 is off: the game's record is category 6, clip 50, not 6, 51"
    ));
    assert_eq!(b.unlock(RECORD, 2), Err(DatalogError::Off));
    game.open_datalog();
    assert_eq!(
        FakeHost::lines()
            .iter()
            .filter(|l| l.1.contains("is off"))
            .count(),
        2,
        "once"
    );
}

pub fn native_unlocks_post_the_notice() {
    let (game, b) = crucible();
    b.unlock(RECORD, 1).unwrap();
    assert_eq!(game.log().notices, 0, "the Datalog command is still locked");
    game.unlock_command();
    b.unlock(RECORD, 2).unwrap();
    b.unlock(RECORD, 2).unwrap();
    assert_eq!(game.log().notices, 1);
    assert_eq!(game.script_set_pair(5, 14, true), 0, "page 1 was open");
    assert_eq!(game.script_set_pair(5, 14, false), 0);
    assert_eq!(b.pages(RECORD), Some(0), "the plain pair closes every page");
    assert_eq!(game.script_set_pair(5, 14, true), 1);
    assert_eq!(game.log().notices, 2);
}

pub fn shutdown_removes_the_units_entries() {
    let (game, b) = crucible();
    b.unlock(RECORD, 1).unwrap();
    let body = b.capture();
    assert_eq!(b.shutdown(), 1);
    assert_eq!(
        b.capture().payload,
        vec![0; SLOTS * SLOT_BYTES],
        "nothing left to keep"
    );
    b.restore(Some(&body));
    assert_eq!(game.entries(5), vec![]);
    assert_eq!(b.unlock(RECORD, 1), Err(DatalogError::Unknown));
    assert!(!game.retail(), "the patches stay for the process");
}

pub fn errors_read_well() {
    let cases: [(DatalogError, &str); 11] = [
        (DatalogError::NotNative, "not running inside the game"),
        (
            DatalogError::Unsupported(2),
            "game 2 has no Datalog support yet",
        ),
        (
            DatalogError::Site {
                name: "x",
                rva: 0x10,
                problem: Problem::Bytes,
            },
            "x @ RVA 0x10: ",
        ),
        (
            DatalogError::Section(crystalworkshop_ext_sdk::shared::SectionError::Section),
            "datalog: ",
        ),
        (DatalogError::Pin, "pinned"),
        (
            DatalogError::Patch {
                name: "y",
                rva: 0x20,
            },
            "y @ RVA 0x20: patch write failed",
        ),
        (DatalogError::NotOpen, "not open"),
        (DatalogError::AlreadyOpen, "already open"),
        (DatalogError::Unknown, "no such entry"),
        (DatalogError::Off, "is off"),
        (DatalogError::Page(3), "no page 3"),
    ];
    for (e, text) in cases {
        assert!(e.to_string().contains(text), "{e}");
    }
    for (r, text) in [
        (Refusal::Clip(3), "clip index 3"),
        (Refusal::Name, "1 to 13"),
        (Refusal::Pages(0), "0 pages"),
        (Refusal::Taken, "another entry"),
        (Refusal::Claimed(9), "category 9 belongs"),
        (Refusal::Full, "full"),
    ] {
        assert!(r.to_string().contains(text), "{r}");
    }
    assert_eq!(Category::Own(15).number(), 15);
    let s = Section::default();
    assert_eq!(s.lock().owner, 0);
    let b = book("test.debug", vec![analect(1)]);
    assert!(format!("{b:?}").contains("test.debug"));
    assert_eq!((b.unit(), b.entries().len()), ("test.debug", 1));
    assert!(b.store().is_none());
    assert_eq!(
        DatalogError::from(crystalworkshop_ext_sdk::shared::SectionError::Game(2)),
        DatalogError::Section(crystalworkshop_ext_sdk::shared::SectionError::Game(2))
    );
}
