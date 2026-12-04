//! Steps of `lifecycle.feature`: `lifecycle!`, `image::Ledger`,
//! `sites::verify_logged`/`passes`, `PerSave::open_in`,
//! `Init::register_settings` and `testing::FakeImage`.
use super::Sdk;
use crystalworkshop_ext_sdk::abi::{GAME_XIII, LOADED, SaveEvent, level, status};
use crystalworkshop_ext_sdk::host::Host;
use crystalworkshop_ext_sdk::image::{Code, Ledger};
use crystalworkshop_ext_sdk::log::Tag;
use crystalworkshop_ext_sdk::param::Param;
use crystalworkshop_ext_sdk::per_save::{Mode, Opening, Params, PerSave};
use crystalworkshop_ext_sdk::sites::{self, NoForeignCode};
use crystalworkshop_ext_sdk::testing::{self, FakeHost, FakeImage, FakeMemory};
use crystalworkshop_ext_sdk::unit::{Init, InitError, InitResult, run_init};
use cucumber::then;
use std::cell::Cell;

static ENABLED: Param = Param::flag("Enabled", false);
static PARAMS: Params = Params::new(1, &ENABLED, &[]);
static STORE: PerSave = PerSave::new("bdd.life", &PARAMS);

crystalworkshop_ext_sdk::lifecycle! { host: HOST, store: STORE }

const TAG: Tag = Tag::new("bdd unit", "3.1.0");

crystalworkshop_ext_sdk::sites! {
    const TABLE = {
        "Retail" @ 0x100 = [0x55, 0x8b, 0xec, 0x83, 0xec, 0x10], call;
        "Data" @ 0x200 = [1, 2, 3, 4], anchor;
    }
}

crystalworkshop_ext_sdk::settings! {
    mod provider {
        id: "bdd.life",
        name: "Life",
        author: "Test",
        release: "1.0.0",
        help: "",
        game: crystalworkshop_ext_sdk::abi::GAME_XIII,
        controls: |b| b.section("s", "Section", ""),
    }
}

/// A fresh fake host that the lifecycle's `log` reaches.
fn attach(w: &mut Sdk) -> Host {
    w.host = Some(Box::new(FakeHost::new(GAME_XIII)));
    let host = w.live();
    HOST.set(&host);
    host
}

fn image() -> FakeImage {
    let code = FakeImage::new();
    code.put(0x10, &[1, 2, 3]);
    code.put(0x20, &[4, 5]);
    code
}

#[then("the lifecycle log drops lines without a host and its save handler reaches the store")]
fn lifecycle(w: &mut Sdk) {
    w.host = Some(Box::new(FakeHost::new(GAME_XIII)));
    HOST.clear();
    log(level::INFO, "nobody hears this");
    assert!(!FakeHost::logged("nobody hears this"));
    HOST.set(&w.live());
    log(level::INFO, "the host hears this");
    assert!(FakeHost::logged("the host hears this"));
    assert_eq!(TAG.to_string(), "bdd unit 3.1.0");
    let built = Tag::new("bdd unit", "3.1.0");
    assert_eq!(
        (built, built.name, built.version),
        (TAG, "bdd unit", "3.1.0")
    );
    STORE.open(None, 8);
    on_save(&testing::event(LOADED, Some(5), Some([3; 32]), 1));
    assert_eq!(STORE.active().map(|k| k.slot), Some(5));
    HOST.clear();
}

#[then("a written group is restored, leaving another writer's bytes")]
fn restored(w: &mut Sdk) {
    attach(w);
    let ledger = Ledger::new(TAG, log);
    let code = image();
    assert_eq!(
        ledger.write_group(&code, &[(0x10, vec![9, 9, 9]), (0x20, vec![8, 8])]),
        Ok(())
    );
    assert_eq!((ledger.len(), ledger.is_empty()), (2, false));
    code.put(0x10, &[0xcc]);
    assert!(ledger.restore_all(&code));
    assert_eq!(
        (code.get(0x10, 3), code.get(0x20, 2)),
        (vec![0xcc, 9, 9], vec![4, 5])
    );
    assert!(ledger.is_empty());
    assert_eq!(ledger.write_group(&code, &[(0x20, vec![7, 7])]), Ok(()));
    ledger.forget();
    assert!(ledger.restore_all(&code));
    assert_eq!(code.get(0x20, 2), [7, 7]);
    HOST.clear();
}

#[then("a failed write rolls its group back and names the site")]
fn rolled_back(w: &mut Sdk) {
    attach(w);
    let ledger = Ledger::new(TAG, log);
    let code = image();
    code.fail_write(1);
    assert_eq!(
        ledger.write_group(&code, &[(0x10, vec![9, 9, 9]), (0x20, vec![8, 8])]),
        Err(0x20)
    );
    assert_eq!(code.get(0x10, 3), [1, 2, 3]);
    assert_eq!(ledger.write_group(&code, &[(0x30, vec![1])]), Err(0x30));
    code.fail_writes(true);
    code.fail_writes(false);
    code.fail_write(4);
    code.fail_write(5);
    assert_eq!(
        ledger.write_group(&code, &[(0x20, vec![8, 8]), (0x10, vec![9, 9, 9])]),
        Err(0x10)
    );
    assert!(FakeHost::logged(
        "bdd unit 3.1.0: rollback at RVA 0x20 failed"
    ));
    assert!(ledger.is_empty());
    HOST.clear();
}

#[then("a site that cannot be put back is logged")]
fn not_restored(w: &mut Sdk) {
    attach(w);
    let ledger = Ledger::new(TAG, log);
    let code = image();
    assert_eq!(ledger.write_group(&code, &[(0x20, vec![8, 8])]), Ok(()));
    code.fail_writes(true);
    assert!(!ledger.restore_all(&code));
    assert!(FakeHost::logged(
        "bdd unit 3.1.0: the site at RVA 0x20 could not be restored"
    ));
    assert_eq!(FakeHost::lines()[0].0, level::ERROR);
    HOST.clear();
}

#[then("a passing table logs nothing and a changed site shows what was found")]
fn verified(w: &mut Sdk) {
    let host = attach(w);
    let code = FakeImage::with(&[TABLE]);
    assert!(sites::passes(TABLE, host.image(), &code, &NoForeignCode));
    assert!(sites::verify_logged(
        &host,
        TAG,
        "core",
        TABLE,
        &code,
        &NoForeignCode
    ));
    assert!(FakeHost::lines().is_empty());
    code.put(0x203, &[0xff]);
    assert!(!sites::passes(TABLE, host.image(), &code, &NoForeignCode));
    assert!(!sites::verify_logged(
        &host,
        TAG,
        "",
        TABLE,
        &code,
        &NoForeignCode
    ));
    assert!(FakeHost::logged(
        "bdd unit 3.1.0: Data @ 0x00400200: bytes differ from the verified build (found [01 02 03 ff], expected [01 02 03 04])"
    ));
    code.remove(0x200, 4);
    assert!(!sites::verify_logged(
        &host,
        TAG,
        "data",
        TABLE,
        &code,
        &NoForeignCode
    ));
    assert!(FakeHost::logged(
        "bdd unit 3.1.0: data: Data @ 0x00400200: outside the loaded image (found [], expected"
    ));
    HOST.clear();
}

#[then("another component's detour is accepted and logged with the scope")]
fn foreign(w: &mut Sdk) {
    let host = attach(w);
    let code = FakeImage::with(&[TABLE]);
    let entry = host.image().address(0x100);
    let dest = 0x7000_0000usize;
    let rel = (dest as u32).wrapping_sub(entry as u32 + 5).to_le_bytes();
    code.put(0x100, &[0xe9, rel[0], rel[1], rel[2], rel[3]]);
    let memory = FakeMemory {
        executable: vec![(dest, 0x100)],
        dwords: vec![],
    };
    assert!(sites::verify_logged(
        &host,
        TAG,
        "XIII Steam: core",
        TABLE,
        &code,
        &memory
    ));
    assert!(FakeHost::logged(
        "bdd unit 3.1.0: XIII Steam: core: Retail @ 0x00400100: another component's detour (jmp rel32 -> 0x70000000); called through it"
    ));
    HOST.clear();
}

static OPEN: PerSave = PerSave::new("bdd.open", &PARAMS);

fn open_save(event: &SaveEvent) -> i32 {
    OPEN.on_event(event)
}

thread_local! {
    static WORD: Cell<&'static str> = const { Cell::new("") };
    static PLURAL: Cell<bool> = const { Cell::new(true) };
}

fn opened(init: &Init) -> InitResult {
    let (subject, plural) = if PLURAL.with(Cell::get) {
        ("settings", true)
    } else {
        ("HP", false)
    };
    let o = Opening {
        tag: TAG,
        log,
        on_save: open_save,
        default_slots: 40,
        subject,
        plural,
    };
    WORD.with(|w| w.set(OPEN.open_in(init, &o)));
    Ok(())
}

#[then("the store opens with the host's slot count and its save events")]
fn store_opens(w: &mut Sdk) {
    attach(w);
    PLURAL.with(|p| p.set(true));
    assert_eq!(unsafe { run_init(w.context(), opened) }, 0);
    assert_eq!(WORD.with(Cell::get), "save events");
    assert_eq!(
        (OPEN.mode(), OPEN.header().map(|h| h.slots)),
        (Mode::Fresh, Some(100))
    );
    FakeHost::deliver(&testing::event(LOADED, Some(2), Some([1; 32]), 1));
    assert_eq!(OPEN.active().map(|k| k.slot), Some(2));
    HOST.clear();
}

#[then("refused services say what lasts for the session")]
fn store_refused(w: &mut Sdk) {
    attach(w);
    PLURAL.with(|p| p.set(true));
    FakeHost::fail_services(status::STATE_CONFLICT, 0, 0, status::UNAVAILABLE);
    assert_eq!(unsafe { run_init(w.context(), opened) }, 0);
    assert_eq!(WORD.with(Cell::get), "no save events");
    assert!(FakeHost::logged(
        "bdd unit 3.1.0: host storage refused bdd.open.per_save (Register(-8)); settings last for this session"
    ));
    assert!(FakeHost::logged(&format!(
        "bdd unit 3.1.0: save events refused ({}); settings cannot follow the save slot",
        status::UNAVAILABLE
    )));
    attach(w);
    w.fake().context_mut().save_events = None;
    PLURAL.with(|p| p.set(false));
    assert_eq!(unsafe { run_init(w.context(), opened) }, 0);
    assert!(FakeHost::logged(
        "bdd unit 3.1.0: no save events; HP lasts for this session (off at start)"
    ));
    assert_eq!(OPEN.header().map(|h| h.slots), Some(40));
    HOST.clear();
}

fn registered(init: &Init) -> InitResult {
    if init.register_settings(TAG, provider::ID, provider::query) {
        Ok(())
    } else {
        Err(InitError::REFUSED)
    }
}

#[then("the provider is registered, refused or missing its service")]
fn provider_registered(w: &mut Sdk) {
    attach(w);
    assert_eq!(unsafe { run_init(w.context(), registered) }, 0);
    assert_eq!(FakeHost::providers()[0].0, "bdd.life");
    FakeHost::fail_services(0, 0, status::STATE_CONFLICT, 0);
    assert_ne!(unsafe { run_init(w.context(), registered) }, 0);
    assert!(FakeHost::logged(
        "bdd unit 3.1.0: settings provider refused (-8)"
    ));
    w.fake().context_mut().settings = None;
    assert_ne!(unsafe { run_init(w.context(), registered) }, 0);
    assert!(FakeHost::logged(
        "bdd unit 3.1.0: no settings service; no menu"
    ));
    HOST.clear();
}

#[then("the fake image is seeded from site tables and fails chosen writes")]
fn fake_image(_: &mut Sdk) {
    let code = FakeImage::with(&[TABLE]);
    assert!(code.holds(&[TABLE]));
    let mut out = [0u8; 4];
    assert!(code.read(0x200, &mut out) && out == [1, 2, 3, 4]);
    code.remove(0x201, 1);
    assert!(!code.read(0x200, &mut out) && !code.holds(&[TABLE]));
    assert_eq!(code.get(0x200, 4), [1, 0, 3, 4]);
    code.fail_write(0);
    assert!(!code.write(0x201, &[2]));
    assert!(code.write(0x201, &[2]) && code.holds(&[TABLE]));
    code.fail_writes(true);
    assert!(!code.write(0x201, &[2]));
    assert_eq!(code.writes(), 3);
}
