//! Steps of `menu.feature`.
use super::Sdk;
use crystalworkshop_ext_sdk::abi::{GAME_LR, GAME_XIII, GAME_XIII_2};
use crystalworkshop_ext_sdk::host::Host;
use crystalworkshop_ext_sdk::menu::profiles::{self, Edition, PROFILES};
use crystalworkshop_ext_sdk::menu::registry::{self, InsertError, Registry, RegistryError, Table};
use crystalworkshop_ext_sdk::menu::{
    self, DispatchFn, Entry, Event, FIRST_ID, LAST_ID, MenuError, Selected, TextError, is_mod_id,
};
use crystalworkshop_ext_sdk::sites::Problem;
use crystalworkshop_ext_sdk::testing::{FakeGame, FakeHost, FakeMemory, GAME_BASE};
use cucumber::{given, then, when};
use std::cell::Cell;

fn feature_hello(selected: &Selected) {
    // SAFETY: the fake menu address is observed, never dereferenced.
    assert_eq!(unsafe { selected.native_menu_object() }, 0x1000_0000);
    selected
        .show_message("Hello from the menu feature")
        .unwrap();
}

fn quiet(_: &Selected) {}

fn boom(_: &Selected) {
    panic!("a unit's callback panicked");
}

thread_local! {
    static EDITED: Cell<u32> = const { Cell::new(0) };
}

fn edits(selected: &Selected) {
    EDITED.with(|e| e.set(selected.id().value()));
    assert_eq!(selected.game(), selected.id().game());
    selected.set_help("Edited.").unwrap();
    assert_eq!(
        selected.show_message("a|b"),
        Err(MenuError::Text(TextError::Bar))
    );
}

fn entry(label: &str) -> Entry<'_> {
    Entry {
        label,
        help: "Says hello.",
        on_select: feature_hello,
    }
}

fn game_id(name: &str) -> u32 {
    match name {
        "XIII" => GAME_XIII,
        "XIII-2" => GAME_XIII_2,
        "LR" => GAME_LR,
        other => panic!("unknown game {other}"),
    }
}

fn live(host: &FakeHost) -> Host {
    unsafe { Host::from_raw(host.context()) }.unwrap()
}

impl Sdk {
    fn game(&self) -> &FakeGame {
        self.game.as_deref().expect("a fake game")
    }

    fn start_game(&mut self, name: &str) {
        // One fake game at a time: drop the previous one first.
        self.game = None;
        let game = Box::new(FakeGame::new(game_id(name)));
        self.host = Some(Box::new(game.host()));
        self.game = Some(game);
    }
}

#[given(expr = "a fake {word} game with a menu entry {string}")]
fn game_with_entry(w: &mut Sdk, name: String, label: String) {
    w.start_game(&name);
    let id = menu::add_main_entry(&w.live(), &entry(&label)).unwrap();
    w.menu_ids.push(id);
}

#[given("a fake XIII game")]
fn plain_game(w: &mut Sdk) {
    w.start_game("XIII");
}

#[given("a fake XIII game with a panicking menu entry")]
fn panicking(w: &mut Sdk) {
    w.start_game("XIII");
    let entry = Entry {
        label: "Boom",
        help: "",
        on_select: boom,
    };
    menu::add_main_entry(&w.live(), &entry).unwrap();
}

#[given("a fake XIII game whose build stamp differs")]
fn other_build(w: &mut Sdk) {
    w.start_game("XIII");
    w.game().poke(0x118, &[0, 0, 0, 0]);
}

#[when(expr = "a unit adds a menu entry {string}")]
fn unit_adds(w: &mut Sdk, label: String) {
    w.menu_error = menu::add_main_entry(&w.live(), &entry(&label)).err();
}

#[when(expr = "another unit adds a menu entry {string}")]
fn another_unit_adds(w: &mut Sdk, label: String) {
    w.game().as_module(2);
    let id = menu::add_main_entry(&w.live(), &entry(&label)).unwrap();
    w.menu_ids.push(id);
}

#[when(expr = "the game opens its main menu with {int} rows")]
fn open_menu(w: &mut Sdk, retail: usize) {
    w.retail_rows = retail;
    w.game().open_menu(retail);
}

#[when("the player highlights the entry")]
fn highlight(w: &mut Sdk) {
    w.game().select(w.retail_rows);
    w.game().update_help();
}

#[when("the player chooses the entry")]
fn choose_entry(w: &mut Sdk) {
    w.game().select(w.retail_rows);
    w.game().decide();
}

#[when(expr = "the player chooses row {int}")]
fn choose_row(w: &mut Sdk, row: usize) {
    w.game().select(row);
    w.game().decide();
}

#[when("the sub-option list has the cursor")]
fn sub_list(w: &mut Sdk) {
    w.game().open_options(true);
    w.game().update_help();
}

#[then("the last row is the entry")]
fn last_row(w: &mut Sdk) {
    let rows = w.game().rows();
    assert_eq!(rows.len(), w.retail_rows + 1);
    assert_eq!(
        rows.last().copied(),
        w.menu_ids.first().map(|id| id.value())
    );
}

#[then(expr = "the menu has {int} rows")]
fn row_count(w: &mut Sdk, n: usize) {
    let rows = w.game().rows();
    assert_eq!(rows.len(), n);
    let ids: Vec<u32> = w.menu_ids.iter().map(|id| id.value()).collect();
    assert!(rows.ends_with(&ids));
}

#[then(expr = "the help line shows {string}")]
fn help_line(w: &mut Sdk, text: String) {
    assert_eq!(w.game().log().help.last(), Some(&text));
}

#[then(expr = "a notice window says {string}")]
fn notice(w: &mut Sdk, text: String) {
    assert_eq!(w.game().log().messages, [text]);
}

#[then("nothing reached the save write")]
fn no_save_write(w: &mut Sdk) {
    assert!(w.game().log().save_writes.is_empty());
}

#[then(expr = "the game's own decide ran for command {int}")]
fn retail_decide(w: &mut Sdk, id: u32) {
    assert_eq!(w.game().log().save_writes, [id]);
}

#[then("the game's own help line ran")]
fn retail_help(w: &mut Sdk) {
    assert_eq!(w.game().log().retail_help, 1);
}

#[then("the patches were written once")]
fn written_once(w: &mut Sdk) {
    assert_eq!(w.game().log().writes, 3);
    assert_eq!(w.game().log().pins, 2);
    assert_eq!(w.game().registry().lock().owner, 1);
}

#[then(expr = "a third entry is refused because all {int} mod rows are taken")]
fn third_refused(w: &mut Sdk, capacity: usize) {
    let e = menu::add_main_entry(&w.live(), &entry("Third")).unwrap_err();
    assert_eq!(e, MenuError::Full { capacity });
    assert!(e.to_string().contains("mod rows of this menu are taken"));
}

#[then(expr = "it is refused at {string} and nothing was written")]
fn refused_at(w: &mut Sdk, name: String) {
    match w.menu_error {
        Some(MenuError::Site {
            name: at,
            problem: Problem::Bytes,
            ..
        }) => assert_eq!(at, name),
        other => panic!("expected a site refusal, got {other:?}"),
    }
    assert_eq!(w.game().log().writes, 0);
}

#[then("every profile derives the documented call bytes and help slot values")]
fn derived(_: &mut Sdk) {
    let want = [
        (
            [0xe8, 0x00, 0xd6, 0x06, 0x00],
            [0xe8, 0x63, 0x00, 0x00, 0x00],
            0x009e_80b0,
        ),
        (
            [0xe8, 0x3a, 0x78, 0x05, 0x00],
            [0xe8, 0xc7, 0xeb, 0xff, 0xff],
            0x0087_a5e0,
        ),
        (
            [0xe8, 0xa2, 0x36, 0x06, 0x00],
            [0xe8, 0xae, 0xff, 0xff, 0xff],
            0x0082_f430,
        ),
    ];
    for (p, (append, decide, slot)) in PROFILES.iter().zip(want) {
        assert_eq!(
            (p.append.retail(), p.decide.retail()),
            (append, decide),
            "{}",
            p.title
        );
        assert_eq!(0x40_0000 + p.help.target, slot);
        assert_eq!((p.edition, p.edition.text()), (Edition::Steam, "Steam"));
        assert_eq!(profiles::for_game(p.game), Some(*p));
    }
    assert_eq!(
        profiles::call_bytes(0x10, 0x10),
        [0xe8, 0xfb, 0xff, 0xff, 0xff]
    );
}

#[then("the mod rows are 6 in XIII, 2 in XIII-2 and 6 in LIGHTNING RETURNS")]
fn mod_rows(_: &mut Sdk) {
    let counts: Vec<_> = [GAME_XIII, GAME_XIII_2, GAME_LR]
        .into_iter()
        .map(menu::capacity)
        .collect();
    assert_eq!(counts, [Some(6), Some(2), Some(6)]);
    assert_eq!(menu::capacity(9), None);
    assert_eq!(
        PROFILES.map(|p| p.retail_rows + p.entries()),
        [profiles::ROWS; 3]
    );
}

#[then("empty, long, non-ASCII and barred texts are refused with their reasons")]
fn texts(w: &mut Sdk) {
    let host = w.live();
    let long = "x".repeat(64);
    for (label, help, e) in [
        ("", "", TextError::Empty),
        (long.as_str(), "", TextError::TooLong { max: 63 }),
        ("x", "é", TextError::NotPrintable),
    ] {
        let entry = Entry {
            label,
            help,
            on_select: quiet,
        };
        let got = menu::add_main_entry(&host, &entry).unwrap_err();
        assert_eq!(got, MenuError::Text(e));
        assert_eq!(got.to_string(), e.to_string());
    }
    for (e, text) in [
        (TextError::Empty, "empty"),
        (TextError::TooLong { max: 3 }, "longer than 3"),
        (TextError::NotPrintable, "printable ASCII"),
        (TextError::Bar, "'|'"),
    ] {
        assert!(e.to_string().contains(text));
    }
    // A bar is fine in labels and help; only notices split at it.
    let entry = Entry {
        label: "$key|ok",
        help: "help|ok",
        on_select: edits,
    };
    let id = menu::add_main_entry(&host, &entry).unwrap();
    w.game().open_menu(10);
    w.game().select(11);
    w.game().decide();
    assert_eq!(EDITED.with(Cell::get), id.value());
    assert_eq!(
        w.game().log().help.last().map(String::as_str),
        Some("Edited.")
    );
    assert!(w.game().log().messages.is_empty());
}

#[then("the other unit cannot edit or remove the first entry")]
fn not_theirs(w: &mut Sdk) {
    let first = w.menu_ids[0];
    assert_eq!(menu::set_help(first, "x"), Err(MenuError::Unknown(first)));
    assert_eq!(menu::remove(first), Err(MenuError::Unknown(first)));
    assert!(MenuError::Unknown(first).to_string().contains("0x1000"));
}

#[then("it edits its own help, and the menu shows it")]
fn own_help(w: &mut Sdk) {
    let id = w.menu_ids[1];
    assert_eq!(menu::set_help(id, "changed"), Ok(()));
    assert_eq!(
        menu::set_help(id, "é"),
        Err(MenuError::Text(TextError::NotPrintable))
    );
    w.game().open_menu(14);
    w.game().select(15);
    w.game().update_help();
    assert_eq!(w.game().log().help, ["changed"]);
}

#[then("removing its entry frees the row and a stale choice does nothing")]
fn removed(w: &mut Sdk) {
    let id = w.menu_ids[1];
    assert_eq!(menu::remove(id), Ok(()));
    assert_eq!(menu::remove(id), Err(MenuError::Unknown(id)));
    w.game().decide();
    w.game().update_help();
    assert!(w.game().log().save_writes.is_empty());
    assert_eq!(w.game().log().help.last().map(String::as_str), Some(""));
    w.game().as_module(1);
    assert_eq!(menu::remove_all(GAME_XIII_2), 1);
    assert_eq!(menu::remove_all(GAME_XIII_2), 0);
    assert_eq!(w.game().open_menu(14).len(), 14);
}

#[then("a full list skips the entry with a warning")]
fn full_list(w: &mut Sdk) {
    assert_eq!(w.game().open_menu(16).len(), 16);
    assert!(FakeHost::logged("the list is full (16 rows); entry 0x1000"));
}

#[then("choosing the entry contains the panic and writes nothing")]
fn contained(w: &mut Sdk) {
    w.game().open_menu(10);
    w.game().select(10);
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    w.game().decide();
    std::panic::set_hook(hook);
    assert!(w.game().log().save_writes.is_empty());
}

#[then("malformed dispatch events are ignored")]
fn malformed(w: &mut Sdk) {
    let at = w.game().registry().lock().live().next().unwrap().dispatch;
    let dispatch: DispatchFn = unsafe { core::mem::transmute::<usize, DispatchFn>(at) };
    let short = Event {
        size: 4,
        id: 0,
        game: 0,
        menu: 0,
        image_base: 0,
        registry: core::ptr::null(),
        user: 0,
    };
    unsafe {
        dispatch(core::ptr::null());
        dispatch(&short);
    }
}

#[then(
    "XIII's disabled mod row and option list, XIII-2's character pick and LIGHTNING RETURNS' closed gate pass to the game"
)]
fn sub_states(w: &mut Sdk) {
    w.game = None;
    let hello = entry("Hello");
    let fake = FakeGame::new(GAME_XIII);
    let fh = fake.host();
    menu::add_main_entry(&live(&fh), &hello).unwrap();
    fake.open_menu(10);
    fake.select(10);
    fake.open_options(true);
    fake.update_help();
    assert_eq!(fake.log().retail_help, 1);
    fake.open_options(false);
    fake.disable(10);
    fake.decide();
    assert!(fake.log().messages.is_empty() && fake.log().save_writes.is_empty());
    fake.select(None);
    fake.decide();
    fake.update_help();
    assert_eq!(fake.log().retail_help, 2);
    drop(fake);

    let fake = FakeGame::new(GAME_XIII_2);
    let fh = fake.host();
    menu::add_main_entry(&live(&fh), &hello).unwrap();
    fake.open_menu(14);
    fake.select(14);
    fake.pick_character(true);
    fake.update_help();
    assert_eq!(fake.log().retail_help, 1);
    fake.pick_character(false);
    fake.open_options(true);
    fake.update_help();
    assert_eq!(fake.log().retail_help, 2);
    drop(fake);

    let fake = FakeGame::new(GAME_LR);
    let fh = fake.host();
    menu::add_main_entry(&live(&fh), &hello).unwrap();
    fake.open_menu(10);
    fake.select(10);
    fake.set_gate(false);
    fake.decide();
    // Gate closed: the game's own decide runs (and does nothing in game).
    assert_eq!(fake.log().save_writes, [FIRST_ID]);
    assert!(fake.log().messages.is_empty());
    fake.set_gate(true);
    fake.pick_character(true);
    fake.open_options(true);
    fake.update_help();
    // LR's help line caches by prefix: the SDK clears it first.
    assert_eq!(fake.log().help, ["", "Says hello."]);
}

#[then("a missing table, a failed pin and a failed write leave the retail bytes")]
fn services(w: &mut Sdk) {
    let host = w.live();
    let g = w.game();
    let p = g.profile();
    g.fail_registry(true);
    assert_eq!(
        menu::add_main_entry(&host, &entry("x")),
        Err(MenuError::Registry(RegistryError::Section))
    );
    g.fail_registry(false);
    g.fail_pin(true);
    let e = menu::add_main_entry(&host, &entry("x")).unwrap_err();
    assert_eq!(e, MenuError::Pin);
    assert!(e.to_string().contains("pinned"));
    g.fail_pin(false);
    assert_eq!(g.log().writes, 0);
    g.fail_write(Some(2));
    let e = menu::add_main_entry(&host, &entry("x")).unwrap_err();
    assert!(matches!(e, MenuError::Patch { .. }));
    assert!(e.to_string().contains("patch write failed"));
    assert_eq!(g.bytes(p.append.rva, 5), p.append.retail());
    assert_eq!(g.bytes(p.decide.rva, 5), p.decide.retail());
    g.fail_write(None);
}

#[then("another mod's patch, a moved global and a short image are refused")]
fn refusals(w: &mut Sdk) {
    let host = w.live();
    let g = w.game();
    let p = g.profile();
    for (rva, retail) in [
        (p.append.rva, p.append.retail()),
        (p.decide.rva, p.decide.retail()),
    ] {
        g.poke(rva, &[0xe8, 1, 2, 3, 4]);
        let e = menu::add_main_entry(&host, &entry("x")).unwrap_err();
        assert!(matches!(
            e,
            MenuError::Site {
                problem: Problem::Bytes,
                ..
            }
        ));
        assert!(e.to_string().contains("only the Steam builds"));
        g.poke(rva, &retail);
    }
    let slot = g.bytes(p.help.rva, 4);
    g.poke(p.help.rva, &[1, 2, 3, 4]);
    assert!(menu::add_main_entry(&host, &entry("x")).is_err());
    g.poke(p.help.rva, &slot);
    let ptr = p.pointers[0];
    g.poke(ptr.rva + 2, &[0; 4]);
    assert!(menu::add_main_entry(&host, &entry("x")).is_err());
    g.poke(ptr.rva + 2, &(GAME_BASE as u32 + ptr.target).to_le_bytes());
    g.poke(ptr.rva, &[0x90, 0x90]);
    assert!(menu::add_main_entry(&host, &entry("x")).is_err());
    g.poke(ptr.rva, ptr.prefix);
    let mut fh = g.host();
    fh.context_mut().game_size = 0x1000;
    let e = menu::add_main_entry(&live(&fh), &entry("x")).unwrap_err();
    assert!(matches!(
        e,
        MenuError::Site {
            problem: Problem::OutsideImage,
            ..
        }
    ));
    // Registered once, a host whose image ends before the help slot.
    let fh = g.host();
    menu::add_main_entry(&live(&fh), &entry("x")).unwrap();
    let mut fh = g.host();
    fh.context_mut().game_size = 0x70_0000;
    let e = menu::add_main_entry(&live(&fh), &entry("x")).unwrap_err();
    assert!(matches!(
        e,
        MenuError::Site {
            problem: Problem::OutsideImage,
            rva: 0x00d5_4ae8,
            ..
        }
    ));
}

#[then("a later unit refuses when the owner's patches were replaced")]
fn replaced(w: &mut Sdk) {
    let g = w.game();
    let p = g.profile();
    let fh = g.host();
    let host = live(&fh);
    g.as_module(2);
    let owned = g.bytes(p.decide.rva, 5);
    g.poke(p.decide.rva, &p.decide.retail());
    assert!(matches!(
        menu::add_main_entry(&host, &entry("y")),
        Err(MenuError::Site { .. })
    ));
    g.poke(p.decide.rva, &owned);
    g.fail_pin(true);
    assert_eq!(
        menu::add_main_entry(&host, &entry("y")),
        Err(MenuError::Pin)
    );
    g.fail_pin(false);
    assert!(menu::add_main_entry(&host, &entry("y")).is_ok());
}

#[then("a foreign entry detour at a called function is accepted")]
fn foreign(w: &mut Sdk) {
    w.game = None;
    let add_item = GAME_BASE as u32 + profiles::XIII_STEAM.add_item;
    let memory = FakeMemory {
        executable: vec![(0x6000_0000, 0x100)],
        dwords: vec![],
    };
    let fake = FakeGame::with_memory(GAME_XIII, memory);
    let jmp = 0x6000_0010u32.wrapping_sub(add_item + 5).to_le_bytes();
    fake.poke(
        profiles::XIII_STEAM.add_item,
        &[0xe9, jmp[0], jmp[1], jmp[2], jmp[3]],
    );
    let fh = fake.host();
    assert!(menu::add_main_entry(&live(&fh), &entry("x")).is_ok());
}

#[then("the table checks its layout and game, caps its records and rotates its messages")]
fn table(_: &mut Sdk) {
    let r = Registry::default();
    let mut t = r.lock();
    assert_eq!(t.prepare(GAME_XIII), Ok(()));
    assert_eq!(t.prepare(GAME_LR), Err(RegistryError::Game(GAME_XIII)));
    let a = t.insert(1, 7, 1, 2, "A", "a").unwrap();
    assert_eq!(t.insert(1, 7, 1, 2, "B", ""), Err(InsertError::Full));
    assert!(t.set_help(Some(7), a, "new") && !t.set_help(Some(8), a, "no"));
    assert_eq!(&t.find(a).unwrap().help[..4], b"new\0");
    assert_eq!((t.remove(8, None), t.remove(7, Some(a))), (0, 1));
    t.next_id = LAST_ID + 1;
    assert_eq!(t.insert(1, 7, 1, 2, "C", ""), Err(InsertError::Ids));
    let first = t.message("one");
    for _ in 1..registry::MESSAGES {
        assert_ne!(t.message("m"), first);
    }
    assert_eq!(t.message("again"), first);
    t.size = 1;
    assert!(matches!(
        t.prepare(GAME_XIII),
        Err(RegistryError::Layout { size: 1, .. })
    ));
    drop(t);
    let mut full: Table = unsafe { core::mem::zeroed() };
    full.prepare(GAME_XIII).unwrap();
    for _ in 0..registry::ENTRIES {
        full.insert(64, 1, 1, 1, "x", "").unwrap();
    }
    assert_eq!(full.insert(64, 1, 1, 1, "x", ""), Err(InsertError::Full));
    assert!(is_mod_id(FIRST_ID) && !is_mod_id(LAST_ID + 1) && !is_mod_id(9));
    let name = String::from_utf16(&registry::section_name(3, 0x1f)).unwrap();
    assert_eq!(name, "Local\\crystalworkshop-ext-sdk.menu.1.3.0000001f\0");
    for (e, text) in [
        (RegistryError::Section, "could not be mapped"),
        (
            RegistryError::Layout {
                magic: 1,
                layout: 2,
                size: 3,
            },
            "layout 2, 3 bytes",
        ),
        (RegistryError::Game(3), "belongs to game 3"),
    ] {
        assert!(e.to_string().contains(text));
        assert!(MenuError::Registry(e).to_string().contains(text));
    }
}

#[then("its lock is exclusive across threads")]
fn exclusive(_: &mut Sdk) {
    static SHARED: Registry = Registry::new();
    let held = SHARED.lock();
    let waiter = std::thread::spawn(|| SHARED.lock().next_message += 1);
    std::thread::sleep(std::time::Duration::from_millis(20));
    assert_eq!(held.next_message, 0);
    drop(held);
    waiter.join().unwrap();
    assert_eq!(SHARED.lock().next_message, 1);
}

#[then("games without a profile are refused")]
fn no_profile(w: &mut Sdk) {
    w.start_game("XIII");
    let mut fh = FakeHost::new(GAME_XIII);
    fh.context_mut().game = 9;
    let e = menu::add_main_entry(&live(&fh), &entry("x")).unwrap_err();
    assert_eq!(e, MenuError::UnsupportedGame(9));
    assert!(e.to_string().contains("game 9"));
    w.start_game("LR");
    w.game().registry().lock().prepare(GAME_XIII).unwrap();
    let e = menu::add_main_entry(&w.live(), &entry("x")).unwrap_err();
    assert_eq!(e, MenuError::Registry(RegistryError::Game(GAME_XIII)));
}

#[then("without a fake game every menu call reports it is not inside the game")]
fn not_native(w: &mut Sdk) {
    w.game = None;
    let fh = FakeHost::new(GAME_XIII);
    let host = live(&fh);
    if cfg!(all(windows, target_arch = "x86")) {
        return;
    }
    let e = menu::add_main_entry(&host, &entry("x")).unwrap_err();
    assert_eq!(e, MenuError::NotNative);
    assert!(e.to_string().contains("inside the game"));
    assert_eq!(menu::remove_all(GAME_XIII), 0);
}
