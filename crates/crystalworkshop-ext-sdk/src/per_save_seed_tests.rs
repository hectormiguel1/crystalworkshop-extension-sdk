use super::*;
use crate::abi::{self, LOADED, NEW_GAME, SAVE_BEGIN, SAVE_FAILED, SAVED};
use crate::testing::{self, FakeHost};
use std::cell::{Cell, RefCell};

const ID: &str = "seed.test.per_save";
const REAL: [u8; 32] = [1; 32];
const SEED: Key = Key {
    profile: NEW_GAME_PROFILE,
    slot: 0,
};
const REAL_KEY: Key = Key {
    profile: REAL,
    slot: 0,
};

thread_local! {
    static READS: Cell<usize> = const { Cell::new(0) };
    static FAIL_RECORD_READ: Cell<bool> = const { Cell::new(false) };
    static RESTORES: Cell<usize> = const { Cell::new(0) };
    static NEW_GAMES: Cell<usize> = const { Cell::new(0) };
    static VALUE: RefCell<Option<Body>> = const { RefCell::new(None) };
}

fn host() -> FakeHost {
    READS.with(|value| value.set(0));
    FAIL_RECORD_READ.with(|value| value.set(false));
    RESTORES.with(|value| value.set(0));
    NEW_GAMES.with(|value| value.set(0));
    VALUE.with(|value| *value.borrow_mut() = None);
    FakeHost::new(abi::GAME_XIII)
}

unsafe extern "C" fn read_at(handle: u32, offset: u64, output: *mut u8, length: usize) -> i32 {
    if offset >= RECORDS_AT as u64 {
        READS.with(|value| value.set(value.get() + 1));
        if FAIL_RECORD_READ.with(Cell::get) {
            return status::INVALID_ARGUMENT;
        }
    }
    // SAFETY: the caller provides the existing host buffer contract.
    unsafe { (testing::STATE_API.read_at.unwrap())(handle, offset, output, length) }
}

static API: abi::StateApi = abi::StateApi {
    read_at: Some(read_at),
    ..testing::STATE_API
};

fn region() -> Region {
    Region::register(&API, ID).unwrap()
}

struct Custom;

impl Adapter for Custom {
    fn version(&self) -> u8 {
        1
    }

    fn payload_bytes(&self) -> usize {
        1
    }

    fn layout_hash(&self) -> u32 {
        7
    }

    fn capture(&self) -> Body {
        VALUE.with(|value| {
            value.borrow().clone().unwrap_or(Body {
                enabled: false,
                payload: vec![0],
            })
        })
    }

    fn restore(&self, body: Option<&Body>) {
        RESTORES.with(|value| value.set(value.get() + 1));
        VALUE.with(|value| *value.borrow_mut() = body.cloned());
    }

    fn new_game(&self) {
        NEW_GAMES.with(|value| value.set(value.get() + 1));
    }
}

struct OptedIn;

impl Adapter for OptedIn {
    fn version(&self) -> u8 {
        Custom.version()
    }

    fn payload_bytes(&self) -> usize {
        Custom.payload_bytes()
    }

    fn layout_hash(&self) -> u32 {
        Custom.layout_hash()
    }

    fn capture(&self) -> Body {
        Custom.capture()
    }

    fn restore(&self, body: Option<&Body>) {
        STORE.with(|store| assert!(store.inner.try_lock().is_ok()));
        Custom.restore(body);
    }

    fn new_game(&self) {
        Custom.new_game();
    }

    fn accepts_new_game_seed(&self) -> bool {
        true
    }
}

thread_local! {
    static STORE: PerSave = const { PerSave::new("seed.test", &OptedIn) };
}

fn body(value: u8) -> Body {
    Body {
        enabled: true,
        payload: vec![value],
    }
}

fn event(kind: u32, key: Key, operation: u64) -> SaveEvent {
    testing::event(kind, Some(key.slot), Some(key.profile), operation)
}

fn new_game(store: &PerSave) {
    assert_eq!(
        store.on_event(&testing::event(NEW_GAME, None, None, 0)),
        status::OK
    );
}

fn bytes(seed_version: u8) -> Vec<u8> {
    let mut header = Header::new(2, record_bytes(1), 7);
    header.profiles = vec![NEW_GAME_PROFILE, REAL];
    let mut bytes = vec![0; header.length() as usize];
    bytes[..HEADER_BYTES].copy_from_slice(&header.encode());
    for (index, profile) in header.profiles.iter().enumerate() {
        let at = HEADER_BYTES + index * PROFILE_BYTES;
        bytes[at..at + PROFILE_BYTES].copy_from_slice(profile);
    }
    let seed = encode_record(&SEED, seed_version, &body(9));
    let at = header.offset(0, 0) as usize;
    bytes[at..at + record_bytes(1)].copy_from_slice(&seed);
    let real = encode_record(&REAL_KEY, 1, &body(4));
    let at = header.offset(1, 0) as usize;
    bytes[at..at + record_bytes(1)].copy_from_slice(&real);
    FakeHost::seed_region(ID, REGION_SCHEMA, &bytes);
    bytes
}

#[test]
fn opens_with_reserved_seed() {
    let _host = host();
    bytes(1);
    let before = FakeHost::regions()[0].clone();
    let region = region();
    STORE.with(|store| {
        assert_eq!(store.open(Some(region), 2), Opened::Stored(2));
        assert_eq!(store.mode(), Mode::Ready);
        assert_eq!(store.active(), None);
        assert_eq!(READS.with(Cell::get), 1);
        assert_eq!(RESTORES.with(Cell::get), 1);
        assert_eq!(VALUE.with(|value| value.borrow().clone()), Some(body(9)));
        assert_eq!(NEW_GAMES.with(Cell::get), 0);
        assert_eq!(FakeHost::flushes(), 0);
    });
    let after = FakeHost::regions()[0].clone();
    assert_eq!((after.bytes, after.revision), (before.bytes, 1));
}

#[test]
fn new_game_after_load_restores_reserved_seed() {
    let _host = host();
    bytes(1);
    let region = region();
    STORE.with(|store| {
        assert_eq!(store.open(Some(region), 2), Opened::Stored(2));
        assert_eq!(store.on_event(&event(LOADED, REAL_KEY, 1)), status::OK);
        assert_eq!(store.active(), Some(REAL_KEY));
        assert_eq!(VALUE.with(|value| value.borrow().clone()), Some(body(4)));
        assert_eq!(READS.with(Cell::get), 2);
        assert_eq!(RESTORES.with(Cell::get), 2);
        FakeHost::edit_region(ID, |region| {
            region.bytes[RECORDS_AT..RECORDS_AT + record_bytes(1)].fill(0);
        });
        new_game(store);
        assert_eq!(VALUE.with(|value| value.borrow().clone()), Some(body(9)));
        assert_eq!(store.active(), None);
        VALUE.with(|value| *value.borrow_mut() = Some(body(7)));
        new_game(store);
        assert_eq!(VALUE.with(|value| value.borrow().clone()), Some(body(9)));
        assert_eq!(READS.with(Cell::get), 2);
        assert_eq!(RESTORES.with(Cell::get), 4);
        assert_eq!(NEW_GAMES.with(Cell::get), 0);
        let real_slot = Key {
            profile: REAL,
            slot: 1,
        };
        assert_eq!(store.on_event(&event(SAVE_BEGIN, real_slot, 2)), status::OK);
        assert_eq!(store.on_event(&event(SAVED, real_slot, 2)), status::OK);
        assert_eq!(store.stored(&real_slot), Some(body(9)));
        assert_eq!(FakeHost::regions()[0].revision, 2);
        assert!(
            FakeHost::regions()[0].bytes[RECORDS_AT..RECORDS_AT + record_bytes(1)]
                .iter()
                .all(|&byte| byte == 0)
        );
        let other = Key {
            profile: [2; 32],
            slot: 0,
        };
        assert_eq!(store.on_event(&event(LOADED, other, 3)), status::OK);
        assert_eq!(VALUE.with(|value| value.borrow().clone()), None);
    });
}

#[test]
fn reserved_seed_rejects_bad_crc_or_version() {
    let _host = host();
    bytes(1);
    FakeHost::edit_region(ID, |region| {
        let at = RECORDS_AT + record_bytes(1) - 1;
        region.bytes[at] ^= 1;
    });
    let before = FakeHost::regions()[0].clone();
    let first = region();
    VALUE.with(|value| *value.borrow_mut() = Some(body(7)));
    STORE.with(|store| {
        assert_eq!(store.open(Some(first), 2), Opened::Stored(2));
        assert_eq!(store.mode(), Mode::Ready);
        assert_eq!(READS.with(Cell::get), 1);
        assert_eq!(RESTORES.with(Cell::get), 0);
        assert_eq!(VALUE.with(|value| value.borrow().clone()), Some(body(7)));
        new_game(store);
        assert_eq!(VALUE.with(|value| value.borrow().clone()), Some(body(7)));
        assert_eq!(NEW_GAMES.with(Cell::get), 1);
        assert_eq!(READS.with(Cell::get), 1);
        assert_eq!(RESTORES.with(Cell::get), 0);
    });
    let after = FakeHost::regions()[0].clone();
    assert_eq!((after.bytes, after.revision), (before.bytes, 1));

    let _host = host();
    bytes(2);
    let before = FakeHost::regions()[0].clone();
    let second = region();
    VALUE.with(|value| *value.borrow_mut() = Some(body(7)));
    STORE.with(|store| {
        assert_eq!(store.open(Some(second), 2), Opened::Stored(2));
        assert_eq!(store.mode(), Mode::Ready);
        assert_eq!(READS.with(Cell::get), 1);
        assert_eq!(RESTORES.with(Cell::get), 0);
        assert_eq!(VALUE.with(|value| value.borrow().clone()), Some(body(7)));
        new_game(store);
        assert_eq!(VALUE.with(|value| value.borrow().clone()), Some(body(7)));
        assert_eq!(NEW_GAMES.with(Cell::get), 1);
        assert_eq!(READS.with(Cell::get), 1);
        assert_eq!(RESTORES.with(Cell::get), 0);
    });
    let after = FakeHost::regions()[0].clone();
    assert_eq!((after.bytes, after.revision), (before.bytes, 1));
}

#[test]
fn reserved_seed_ignores_foreign_region() {
    let _host = host();
    bytes(1);
    let before = FakeHost::regions()[0].clone();
    let region = region();
    VALUE.with(|value| *value.borrow_mut() = Some(body(7)));
    STORE.with(|store| {
        assert_eq!(
            store.open(Some(region), 3),
            Opened::Foreign("slot count changed")
        );
        assert_eq!(store.mode(), Mode::Foreign);
        assert_eq!(READS.with(Cell::get), 0);
        assert_eq!(RESTORES.with(Cell::get), 0);
        new_game(store);
        assert_eq!(VALUE.with(|value| value.borrow().clone()), Some(body(7)));
        assert_eq!(NEW_GAMES.with(Cell::get), 1);
        assert_eq!(READS.with(Cell::get), 0);
        assert_eq!(RESTORES.with(Cell::get), 0);
    });
    let after = FakeHost::regions()[0].clone();
    assert_eq!((after.bytes, after.revision), (before.bytes, 1));
}

#[test]
fn custom_adapter_ignores_reserved_seed() {
    let _host = host();
    bytes(1);
    let region = region();
    VALUE.with(|value| *value.borrow_mut() = Some(body(7)));
    let store = PerSave::new("seed.test", &Custom);
    assert_eq!(store.open(Some(region), 2), Opened::Stored(2));
    new_game(&store);
    assert_eq!(VALUE.with(|value| value.borrow().clone()), Some(body(7)));
    assert_eq!(NEW_GAMES.with(Cell::get), 1);
    assert_eq!(READS.with(Cell::get), 0);
    assert_eq!(RESTORES.with(Cell::get), 0);
    assert_eq!(store.on_event(&event(LOADED, SEED, 1)), status::OK);
    assert_eq!(READS.with(Cell::get), 1);
    assert_eq!(RESTORES.with(Cell::get), 1);
    assert_eq!(VALUE.with(|value| value.borrow().clone()), Some(body(9)));
}

#[test]
fn reserved_profile_cannot_be_used_as_real_save() {
    let _host = host();
    let region = region();
    STORE.with(|store| {
        assert_eq!(store.open(Some(region), 2), Opened::Fresh);
        assert_eq!(store.import(&[(SEED, body(9))]), Ok(0));
        assert_eq!(
            (
                FakeHost::regions()[0].schema,
                FakeHost::regions()[0].revision
            ),
            (0, 0)
        );
        assert!(FakeHost::regions()[0].bytes.is_empty());
        assert_eq!(store.import(&[(SEED, body(9)), (REAL_KEY, body(4))]), Ok(1));
        assert_eq!(store.header().unwrap().profiles, vec![REAL]);
        assert_eq!(store.stored(&REAL_KEY), Some(body(4)));
        let reads = READS.with(Cell::get);
        let before = FakeHost::regions()[0].clone();
        let reserved = Key {
            profile: NEW_GAME_PROFILE,
            slot: 1,
        };
        assert_eq!(
            store.on_event(&event(SAVE_BEGIN, reserved, 1)),
            status::INVALID_ARGUMENT
        );
        assert_eq!(store.pending(), 0);
        assert_eq!(
            store.on_event(&event(SAVED, reserved, 1)),
            status::NOT_FOUND
        );
        for kind in [SAVED, SAVE_FAILED] {
            assert_eq!(store.on_event(&event(SAVE_BEGIN, REAL_KEY, 2)), status::OK);
            assert_eq!(
                store.on_event(&event(kind, reserved, 2)),
                status::INVALID_ARGUMENT
            );
            assert_eq!(store.pending(), 0);
            assert_eq!(store.queued(), 0);
        }
        assert_eq!(
            store.on_event(&event(LOADED, reserved, 3)),
            status::INVALID_ARGUMENT
        );
        assert_eq!(READS.with(Cell::get), reads);
        assert_eq!(VALUE.with(|value| value.borrow().clone()), None);
        assert_eq!(store.active(), None);
        let after = FakeHost::regions()[0].clone();
        assert_eq!(
            (after.bytes, after.revision),
            (before.bytes, before.revision)
        );
    });
}

#[test]
fn reopen_discards_cached_seed() {
    let _host = host();
    bytes(1);
    let original = region();
    STORE.with(|store| {
        assert_eq!(store.open(Some(original), 2), Opened::Stored(2));
        assert_eq!(VALUE.with(|value| value.borrow().clone()), Some(body(9)));
        assert_eq!(READS.with(Cell::get), 1);
        assert_eq!(RESTORES.with(Cell::get), 1);
        VALUE.with(|value| *value.borrow_mut() = Some(body(7)));
        assert_eq!(store.open(None, 2), Opened::NoService);
        new_game(store);
        assert_eq!(VALUE.with(|value| value.borrow().clone()), Some(body(7)));
        assert_eq!(RESTORES.with(Cell::get), 1);
        assert_eq!(NEW_GAMES.with(Cell::get), 1);
        let saved = FakeHost::take_region(ID).unwrap();
        FakeHost::seed_region(ID, saved.schema, &saved.bytes);
        let reopened = region();
        assert_eq!(store.open(Some(reopened), 2), Opened::Stored(2));
        assert_eq!(VALUE.with(|value| value.borrow().clone()), Some(body(9)));
        assert_eq!(READS.with(Cell::get), 2);
        assert_eq!(RESTORES.with(Cell::get), 2);
        let saved = FakeHost::take_region(ID).unwrap();
        FakeHost::seed_region(ID, saved.schema, &saved.bytes);
        let failing = region();
        FAIL_RECORD_READ.with(|value| value.set(true));
        assert_eq!(store.open(Some(failing), 2), Opened::Stored(2));
        assert_eq!(store.mode(), Mode::Ready);
        assert_eq!(READS.with(Cell::get), 3);
        assert_eq!(RESTORES.with(Cell::get), 2);
        VALUE.with(|value| *value.borrow_mut() = Some(body(7)));
        new_game(store);
        assert_eq!(VALUE.with(|value| value.borrow().clone()), Some(body(7)));
        assert_eq!(NEW_GAMES.with(Cell::get), 2);
        assert_eq!(READS.with(Cell::get), 3);
    });
}

#[test]
fn reserved_seed_empty_slot_keeps_settings() {
    let _host = host();
    bytes(1);
    FakeHost::edit_region(ID, |region| {
        region.bytes[RECORDS_AT..RECORDS_AT + record_bytes(1)].fill(0);
    });
    let region = region();
    VALUE.with(|value| *value.borrow_mut() = Some(body(7)));
    STORE.with(|store| {
        assert_eq!(store.open(Some(region), 2), Opened::Stored(2));
        assert_eq!(store.mode(), Mode::Ready);
        assert_eq!(READS.with(Cell::get), 1);
        assert_eq!(VALUE.with(|value| value.borrow().clone()), Some(body(7)));
        new_game(store);
        assert_eq!(VALUE.with(|value| value.borrow().clone()), Some(body(7)));
        assert_eq!(RESTORES.with(Cell::get), 0);
        assert_eq!(NEW_GAMES.with(Cell::get), 1);
        assert_eq!(READS.with(Cell::get), 1);
    });
}
