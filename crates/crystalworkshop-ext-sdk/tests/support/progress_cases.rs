// Shared progress cases: the unit tests (`src/progress_tests.rs`, through
// `include!`) and the Cucumber steps (`tests/steps/hub.rs`) run each one.
use crystalworkshop_ext_sdk::abi::{self, GAME_LR, GAME_XIII, GAME_XIII_2};
use crystalworkshop_ext_sdk::per_save::{Adapter, Body, PerSave};
use crystalworkshop_ext_sdk::progress::*;
use crystalworkshop_ext_sdk::save_events::EventKind;
use crystalworkshop_ext_sdk::testing::{FakeHost, FakeImage, FakeMemory, event};
use crystalworkshop_ext_sdk::unit::run_init;
use std::cell::Cell;

pub const CASES: &[(&str, fn())] = &[
    (
        "the_clear_save_is_the_last_save_point_at_the_rolled_back_scenario",
        the_clear_save_is_the_last_save_point_at_the_rolled_back_scenario,
    ),
    (
        "a_plain_clear_save_latches_finished_for_its_slot",
        a_plain_clear_save_latches_finished_for_its_slot,
    ),
    (
        "a_later_save_elsewhere_stays_finished_and_a_new_game_clears_it",
        a_later_save_elsewhere_stays_finished_and_a_new_game_clears_it,
    ),
    (
        "an_old_clear_save_without_a_record_latches_on_load",
        an_old_clear_save_without_a_record_latches_on_load,
    ),
    ("the_latch_and_the_record", the_latch_and_the_record),
    (
        "an_unknown_event_reaches_the_store_unchanged",
        an_unknown_event_reaches_the_store_unchanged,
    ),
    (
        "the_getters_are_verified_for_xiii",
        the_getters_are_verified_for_xiii,
    ),
];

/// The live state a save event sees.
pub struct FakeGame {
    scenario: Cell<Option<u32>>,
    savepoint: Cell<Option<SavePoint>>,
}

impl FakeGame {
    fn at(point: &str, scenario: u32) -> FakeGame {
        FakeGame {
            scenario: Cell::new(Some(scenario)),
            savepoint: Cell::new(Some(name16(point))),
        }
    }
    fn go(&self, point: &str, scenario: u32) {
        self.scenario.set(Some(scenario));
        self.savepoint.set(Some(name16(point)));
    }
}

impl Game for FakeGame {
    fn scenario(&self) -> Option<u32> {
        self.scenario.get()
    }
    fn savepoint(&self) -> Option<SavePoint> {
        self.savepoint.get()
    }
}

pub const P: [u8; 32] = [4; 32];

/// A store over a fresh fake region, opened like a unit's `init` does.
pub fn store(progress: &'static Progress) -> (FakeHost, &'static PerSave) {
    let fake = FakeHost::new(GAME_XIII);
    let store: &'static PerSave = Box::leak(Box::new(PerSave::new("test.progress", progress)));
    // SAFETY: a complete fake context.
    let rc = unsafe {
        run_init(fake.context(), |init| {
            let region = init.storage(&store.region_id().unwrap()).unwrap();
            store.open(region, 10);
            Ok(())
        })
    };
    assert_eq!(rc, 0);
    (fake, store)
}

pub fn progress() -> &'static Progress {
    Box::leak(Box::new(Progress::new()))
}

pub fn send(
    p: &Progress,
    s: &PerSave,
    game: &FakeGame,
    kind: u32,
    slot: Option<u32>,
    op: u64,
) -> i32 {
    p.on_event(s, &event(kind, slot, Some(P), op), game)
}

pub fn the_clear_save_is_the_last_save_point_at_the_rolled_back_scenario() {
    let clear = Snapshot::of(&FakeGame::at(CLEAR_SAVE_POINT, SF_EV_LASD_290_END));
    assert!(clear.is_clear_save());
    assert_eq!(clear.savepoint_name(), Some("sp_chpt_lasd_00"));
    assert!(!clear.ending_reached());
    for (point, scenario) in [
        ("sp_chpt_lasd_01", SF_EV_LASD_290_END),
        (CLEAR_SAVE_POINT, SF_EV_LASD_290_END - 10),
        (CLEAR_SAVE_POINT, SF_EV_FFXIII_END),
    ] {
        assert!(
            !Snapshot::of(&FakeGame::at(point, scenario)).is_clear_save(),
            "{point} {scenario}"
        );
    }
    let ending = Snapshot::of(&FakeGame::at("sp_chpt_lasd_01", SF_EV_FFXIII_END));
    assert!(ending.ending_reached());
    let none = Snapshot::default();
    assert!(!none.is_clear_save() && !none.ending_reached());
    assert_eq!(none.savepoint_name(), None);
    // A full 16-byte name has no terminator; a longer one is cut.
    assert_eq!(name16("abcdefghijklmnopq"), *b"abcdefghijklmnop");
    let full = Snapshot {
        scenario: None,
        savepoint: Some(*b"abcdefghijklmnop"),
    };
    assert_eq!(full.savepoint_name(), Some("abcdefghijklmnop"));
    let bad = Snapshot {
        scenario: None,
        savepoint: Some([0xff; 16]),
    };
    assert_eq!(bad.savepoint_name(), None);
}

pub fn a_plain_clear_save_latches_finished_for_its_slot() {
    let p = progress();
    let (_fake, s) = store(p);
    let game = FakeGame::at(CLEAR_SAVE_POINT, SF_EV_LASD_290_END);
    assert!(!p.finished());
    assert_eq!(send(p, s, &game, abi::SAVE_BEGIN, Some(3), 1), 0);
    assert!(p.finished(), "latched before the capture");
    assert_eq!(send(p, s, &game, abi::SAVED, Some(3), 1), 0);
    // Back at the title, load another slot, then the clear save.
    game.go("sp_ra_0010", 8000);
    send(p, s, &game, abi::LOADED, Some(1), 2);
    assert!(!p.finished(), "slot 1 never finished");
    game.go(CLEAR_SAVE_POINT, SF_EV_LASD_290_END);
    send(p, s, &game, abi::LOADED, Some(3), 3);
    assert!(p.finished());
}

pub fn a_later_save_elsewhere_stays_finished_and_a_new_game_clears_it() {
    let p = progress();
    let (_fake, s) = store(p);
    let game = FakeGame::at(CLEAR_SAVE_POINT, SF_EV_LASD_290_END);
    send(p, s, &game, abi::SAVE_BEGIN, Some(3), 1);
    send(p, s, &game, abi::SAVED, Some(3), 1);
    // Postgame: save at a Pulse save station into slot 4.
    game.go("sp_gr_0230", SF_EV_LASD_290_END);
    send(p, s, &game, abi::SAVE_BEGIN, Some(4), 2);
    send(p, s, &game, abi::SAVED, Some(4), 2);
    send(p, s, &game, abi::NEW_GAME, None, 3);
    assert!(!p.finished(), "a new game is not finished");
    game.go("sp_cc_0010", 10);
    send(p, s, &game, abi::SAVE_BEGIN, Some(5), 4);
    send(p, s, &game, abi::SAVED, Some(5), 4);
    game.go("sp_gr_0230", SF_EV_LASD_290_END);
    send(p, s, &game, abi::LOADED, Some(4), 5);
    assert!(p.finished(), "slot 4 carries the latch from its capture");
    game.go("sp_cc_0010", 10);
    send(p, s, &game, abi::LOADED, Some(5), 6);
    assert!(!p.finished(), "the new game's slot");
}

pub fn an_old_clear_save_without_a_record_latches_on_load() {
    let p = progress();
    let (_fake, s) = store(p);
    let game = FakeGame::at(CLEAR_SAVE_POINT, SF_EV_LASD_290_END);
    send(p, s, &game, abi::LOADED, Some(7), 1);
    assert!(p.finished(), "made before the mod was installed");
    // Reading the game fails: nothing is latched.
    let p = progress();
    let (_fake, s) = store(p);
    let blind = FakeGame {
        scenario: Cell::new(None),
        savepoint: Cell::new(None),
    };
    send(p, s, &blind, abi::LOADED, Some(7), 1);
    send(p, s, &blind, abi::SAVE_BEGIN, Some(7), 2);
    assert!(!p.finished());
}

pub fn the_latch_and_the_record() {
    let p = Progress::new();
    let clear = FakeGame::at(CLEAR_SAVE_POINT, SF_EV_LASD_290_END);
    let other = FakeGame::at("sp_ra_0010", 5);
    assert!(!p.latch(EventKind::SaveBegin, &other));
    assert!(
        !p.latch(EventKind::Saved, &clear),
        "only a save begin or a load"
    );
    assert!(!p.latch(EventKind::NewGame, &clear));
    assert!(p.latch(EventKind::Loaded, &clear));
    assert!(!p.latch(EventKind::SaveBegin, &clear), "already finished");
    assert_eq!((p.version(), p.payload_bytes()), (1, 1));
    assert_eq!(
        p.layout_hash(),
        crystalworkshop_ext_sdk::per_save::fnv1a(b"crystalworkshop-ext-sdk.progress: finished")
    );
    assert_eq!(
        p.capture(),
        Body {
            enabled: true,
            payload: vec![1]
        }
    );
    p.new_game();
    assert!(!p.finished());
    p.restore(Some(&Body {
        enabled: true,
        payload: vec![0xff],
    }));
    assert!(p.finished());
    p.restore(Some(&Body {
        enabled: true,
        payload: vec![],
    }));
    assert!(!p.finished(), "a short record reads as not finished");
    p.set_finished(true);
    p.restore(None);
    assert!(!p.finished());
    p.set_finished(true);
    assert_eq!(p.capture().payload, [1]);
    assert!(!Progress::default().finished());
}

pub fn an_unknown_event_reaches_the_store_unchanged() {
    let p = progress();
    let (_fake, s) = store(p);
    let game = FakeGame::at(CLEAR_SAVE_POINT, SF_EV_LASD_290_END);
    assert_eq!(
        send(p, s, &game, 99, Some(1), 1),
        abi::status::INVALID_ARGUMENT
    );
    assert!(!p.finished());
}

pub fn the_getters_are_verified_for_xiii() {
    let table = sites(GAME_XIII).unwrap();
    let names: Vec<&str> = table.iter().map(|s| s.name).collect();
    assert_eq!(
        names,
        [
            "DatabasePartyManager_GetScriptWork",
            "DatabasePartyManager_GetCurrentSavepointName"
        ]
    );
    assert_eq!(table[0].rva, 0x0076_7f90);
    assert_eq!(table[1].rva, 0x0076_9af0);
    assert!(sites(GAME_XIII_2).is_none() && sites(GAME_LR).is_none() && sites(0).is_none());
    let fake = FakeHost::new(GAME_XIII);
    let host = unsafe { crystalworkshop_ext_sdk::host::Host::from_raw(fake.context()) }.unwrap();
    let tag = crystalworkshop_ext_sdk::log::Tag::new("test", "1.0");
    let code = FakeImage::with(&[table]);
    let live = natives(&host, tag, &code, &FakeMemory::default()).unwrap();
    // Off the game the natives are never called.
    assert_eq!((live.scenario(), live.savepoint()), (None, None));
    code.put(table[1].rva, &[0xcc]);
    assert!(natives(&host, tag, &code, &FakeMemory::default()).is_none());
    assert!(FakeHost::logged(
        "test 1.0: progress: DatabasePartyManager_GetCurrentSavepointName"
    ));
    let fake = FakeHost::new(GAME_XIII_2);
    let host = unsafe { crystalworkshop_ext_sdk::host::Host::from_raw(fake.context()) }.unwrap();
    assert!(natives(&host, tag, &code, &FakeMemory::default()).is_none());
    assert!(FakeHost::logged(
        "test 1.0: progress: not available for game 2"
    ));
}
