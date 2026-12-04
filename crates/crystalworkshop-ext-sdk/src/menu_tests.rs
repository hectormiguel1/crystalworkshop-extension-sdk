use super::profiles::{self, Edition, PROFILES};
use super::registry::{self, InsertError, Registry, RegistryError, Table};
use super::*;
use crate::abi::{GAME_LR, GAME_XIII, GAME_XIII_2};
use crate::testing::{FakeGame, FakeHost, FakeMemory, GAME_BASE};
use std::cell::Cell;

fn live(host: &FakeHost) -> Host {
    unsafe { Host::from_raw(host.context()) }.unwrap()
}

thread_local! {
    static CHOSEN: Cell<u32> = const { Cell::new(0) };
}

fn hello(s: &Selected) {
    CHOSEN.with(|c| c.set(s.id().value()));
    assert_eq!(s.game(), s.id().game());
    // SAFETY: the fake menu address is observed, never dereferenced.
    assert_eq!(unsafe { s.native_menu_object() }, 0x1000_0000);
    s.show_message("Hello from a test").unwrap();
    assert_eq!(s.show_message("a|b"), Err(MenuError::Text(TextError::Bar)));
    s.set_help("Chosen.").unwrap();
}

fn boom(_: &Selected) {
    panic!("a unit's callback panicked");
}

fn quiet(_: &Selected) {}

const HELLO: Entry<'static> = Entry {
    label: "Hello",
    help: "Says hello.",
    on_select: hello,
};

#[test]
fn profiles_derive_the_documented_retail_bytes() {
    let calls = [
        (
            &profiles::XIII_STEAM,
            [0xe8, 0x00, 0xd6, 0x06, 0x00],
            [0xe8, 0x63, 0x00, 0x00, 0x00],
        ),
        (
            &profiles::XIII_2_STEAM,
            [0xe8, 0x3a, 0x78, 0x05, 0x00],
            [0xe8, 0xc7, 0xeb, 0xff, 0xff],
        ),
        (
            &profiles::LR_STEAM,
            [0xe8, 0xa2, 0x36, 0x06, 0x00],
            [0xe8, 0xae, 0xff, 0xff, 0xff],
        ),
    ];
    for (p, append, decide) in calls {
        assert_eq!(p.append.retail(), append, "{}", p.title);
        assert_eq!(p.decide.retail(), decide, "{}", p.title);
        assert_eq!(p.edition, Edition::Steam);
        assert!(crate::sites::check_table(p.sites));
    }
    // The help slots hold these values at the preferred base 0x400000.
    let slots = [
        (0x009e_80b0u32, &profiles::XIII_STEAM),
        (0x0087_a5e0, &profiles::XIII_2_STEAM),
        (0x0082_f430, &profiles::LR_STEAM),
    ];
    for (value, p) in slots {
        assert_eq!(0x40_0000 + p.help.target, value);
    }
    assert_eq!(Edition::Steam.text(), "Steam");
    assert_eq!(
        PROFILES.map(|p| p.entries()),
        [6, 2, 6],
        "16 rows minus the game's own"
    );
    assert_eq!(capacity(GAME_XIII_2), Some(2));
    assert_eq!(capacity(9), None);
    assert!(profiles::for_game(GAME_LR).is_some_and(|p| p.layout.decide_gate == Some((0x40, 5))));
}

#[test]
fn the_registry_initializes_checks_and_holds_records() {
    let r = Registry::default();
    let mut t = r.lock();
    assert_eq!(t.prepare(GAME_XIII), Ok(()));
    assert_eq!(
        (t.magic, t.layout, t.next_id),
        (registry::MAGIC, registry::LAYOUT, FIRST_ID)
    );
    assert_eq!(t.prepare(GAME_LR), Err(RegistryError::Game(GAME_XIII)));
    let a = t.insert(2, 7, 1, 2, "A", "help a").unwrap();
    let b = t.insert(2, 8, 1, 2, "B", "").unwrap();
    assert_eq!((a, b), (FIRST_ID, FIRST_ID + 1));
    assert_eq!(t.insert(2, 7, 1, 2, "C", ""), Err(InsertError::Full));
    assert_eq!(t.find(a).map(|r| r.module), Some(7));
    assert!(t.set_help(Some(7), a, "new"));
    assert!(!t.set_help(Some(8), a, "not mine"));
    assert!(t.set_help(None, b, "anyone"));
    assert!(!t.set_help(None, 0, "free record"));
    assert_eq!(&t.find(a).unwrap().help[..4], b"new\0");
    assert_eq!(t.remove(8, Some(a)), 0);
    assert_eq!(t.remove(7, None), 1);
    assert_eq!(t.live().count(), 1);
    t.next_id = LAST_ID + 1;
    assert_eq!(t.insert(16, 7, 1, 2, "D", ""), Err(InsertError::Ids));
    let long = "x".repeat(300);
    let first = t.message(&long);
    let text = unsafe { std::ffi::CStr::from_ptr(first.cast()) };
    assert_eq!(text.to_bytes().len(), registry::MESSAGE_BYTES - 1);
    for _ in 1..registry::MESSAGES {
        assert_ne!(t.message("m"), first);
    }
    assert_eq!(t.message("again"), first);
    t.magic = 1;
    assert!(matches!(
        t.prepare(GAME_XIII),
        Err(RegistryError::Layout { magic: 1, .. })
    ));
    drop(t);
    let mut full: Table = unsafe { core::mem::zeroed() };
    full.prepare(GAME_XIII).unwrap();
    for i in 0..registry::ENTRIES {
        full.insert(64, 1, 1, 1, "x", "").unwrap();
        assert_eq!(full.live().count(), i + 1);
    }
    assert_eq!(full.insert(64, 1, 1, 1, "x", ""), Err(InsertError::Full));
    assert!(is_mod_id(FIRST_ID) && is_mod_id(LAST_ID) && !is_mod_id(9) && !is_mod_id(LAST_ID + 1));
    let name = String::from_utf16(&registry::section_name(2, 0xab)).unwrap();
    assert_eq!(name, "Local\\crystalworkshop-ext-sdk.menu.1.2.000000ab\0");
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
        assert!(e.to_string().contains(text), "{e}");
    }
}

#[test]
fn the_lock_is_exclusive_across_threads() {
    static SHARED: Registry = Registry::new();
    let held = SHARED.lock();
    let waiter = std::thread::spawn(|| {
        let mut t = SHARED.lock();
        t.next_message += 1;
    });
    std::thread::sleep(std::time::Duration::from_millis(20));
    assert_eq!(held.next_message, 0);
    drop(held);
    waiter.join().unwrap();
    assert_eq!(SHARED.lock().next_message, 1);
}

#[test]
fn texts_are_checked() {
    assert_eq!(check_text("", 5, false, true), Err(TextError::Empty));
    assert_eq!(check_text("", 5, true, true), Ok(()));
    assert_eq!(
        check_text("abcdef", 5, true, true),
        Err(TextError::TooLong { max: 5 })
    );
    assert_eq!(check_text("é", 5, true, true), Err(TextError::NotPrintable));
    assert_eq!(
        check_text("a\n", 5, true, true),
        Err(TextError::NotPrintable)
    );
    assert_eq!(check_text("a|b", 5, true, false), Err(TextError::Bar));
    assert_eq!(check_text("$key", 5, false, false), Ok(()));
    for (e, text) in [
        (TextError::Empty, "empty"),
        (TextError::TooLong { max: 3 }, "longer than 3"),
        (TextError::NotPrintable, "printable ASCII"),
        (TextError::Bar, "'|'"),
    ] {
        assert!(e.to_string().contains(text));
    }
}

#[test]
fn an_entry_hooks_once_and_routes_by_id_in_every_game() {
    for (game, retail) in [(GAME_XIII, 10), (GAME_XIII_2, 14), (GAME_LR, 10)] {
        let fake = FakeGame::new(game);
        let fh = fake.host();
        let host = live(&fh);
        let p = fake.profile();
        let id = add_main_entry(&host, &HELLO).unwrap();
        assert_eq!((id.value(), id.game()), (FIRST_ID, game));
        assert!(FakeHost::logged("main menu hooked"));
        assert!(FakeHost::logged("entry 0x1000 \"Hello\" added (1 of"));
        assert_eq!(fake.log().writes, 3);
        let detours = fake.registry().lock().detours;
        let site = GAME_BASE as u32 + p.append.rva;
        assert_eq!(
            fake.bytes(p.append.rva, 5),
            profiles::call_bytes(site, detours[0] as u32)
        );
        assert_eq!(fake.bytes(p.help.rva, 4), (detours[2] as u32).to_le_bytes());

        // The game adds its rows, the menu appends the mod row.
        let rows = fake.open_menu(retail);
        assert_eq!(rows.len(), retail + 1);
        assert_eq!(rows[retail], FIRST_ID);
        assert_eq!(fake.log().added, [("Hello".to_owned(), FIRST_ID)]);
        assert_eq!(fake.log().cursor_calls, 1);

        // Help: mod text for the mod row, the game's own for its rows.
        fake.select(retail);
        fake.update_help();
        let expect: &[&str] = if p.help_clear_first {
            &["", "Says hello."]
        } else {
            &["Says hello."]
        };
        assert_eq!(fake.log().help, expect);
        fake.select(0);
        fake.update_help();
        assert_eq!(fake.log().retail_help, 1);

        // Decide: the mod row runs its function and never reaches the
        // game's decide (which writes the save's progress bit).
        fake.select(retail);
        fake.decide();
        assert_eq!(CHOSEN.with(Cell::get), FIRST_ID);
        assert_eq!(fake.log().messages, ["Hello from a test"]);
        assert!(fake.log().save_writes.is_empty());
        assert_eq!(fake.log().help.last().map(String::as_str), Some("Chosen."));
        // A retail row passes through.
        fake.select(3);
        fake.decide();
        assert_eq!(fake.log().save_writes, [3]);
        // No row: passes through and the game does nothing.
        fake.select(None);
        fake.decide();
        fake.update_help();
        assert_eq!(fake.log().save_writes, [3]);
        assert_eq!(fake.log().retail_help, 2);
    }
}

#[test]
fn sub_states_and_gates_leave_the_game_in_charge() {
    let fake = FakeGame::new(GAME_XIII);
    let fh = fake.host();
    add_main_entry(&live(&fh), &HELLO).unwrap();
    fake.open_menu(10);
    fake.select(10);
    fake.open_options(true);
    fake.update_help();
    assert_eq!(fake.log().retail_help, 1);
    fake.open_options(false);
    fake.disable(10);
    fake.decide();
    assert!(fake.log().messages.is_empty() && fake.log().save_writes.is_empty());

    let fake = FakeGame::new(GAME_XIII_2);
    let fh = fake.host();
    add_main_entry(&live(&fh), &HELLO).unwrap();
    fake.open_menu(14);
    fake.select(14);
    fake.pick_character(true);
    fake.update_help();
    assert_eq!(fake.log().retail_help, 1);
    fake.pick_character(false);
    fake.update_help();
    assert_eq!(fake.log().help, ["Says hello."]);

    let fake = FakeGame::new(GAME_LR);
    let fh = fake.host();
    add_main_entry(&live(&fh), &HELLO).unwrap();
    fake.open_menu(10);
    fake.select(10);
    fake.set_gate(false);
    fake.decide();
    // Gate closed: the game's own decide runs (and does nothing in game).
    assert_eq!(fake.log().save_writes, [FIRST_ID]);
    assert!(fake.log().messages.is_empty());
    fake.pick_character(true);
    fake.open_options(true);
}

#[test]
fn units_share_one_table_and_capacity() {
    let fake = FakeGame::new(GAME_XIII_2);
    let fh = fake.host();
    let host = live(&fh);
    let a = add_main_entry(&host, &HELLO).unwrap();
    fake.as_module(2);
    let b = add_main_entry(
        &host,
        &Entry {
            label: "$mod_b",
            help: "",
            on_select: quiet,
        },
    )
    .unwrap();
    assert_eq!(b.value(), a.value() + 1);
    assert_eq!(fake.log().writes, 3, "the second unit writes no patch");
    assert_eq!(fake.log().pins, 2);
    assert_eq!(fake.registry().lock().owner, 1);
    let refused = add_main_entry(&host, &HELLO).unwrap_err();
    assert_eq!(refused, MenuError::Full { capacity: 2 });
    assert!(refused.to_string().contains("all 2 mod rows"));
    // Unit 2 cannot edit or remove unit 1's entry.
    assert_eq!(set_help(a, "x"), Err(MenuError::Unknown(a)));
    assert_eq!(remove(a), Err(MenuError::Unknown(a)));
    assert_eq!(set_help(b, "changed"), Ok(()));
    assert_eq!(
        set_help(b, "é"),
        Err(MenuError::Text(TextError::NotPrintable))
    );
    assert_eq!(
        fake.open_menu(14),
        [(0..14).collect::<Vec<_>>(), vec![a.value(), b.value()]].concat()
    );
    fake.select(15);
    fake.update_help();
    assert_eq!(fake.log().help, ["changed"]);
    // Removing frees the row: decide on the stale row does nothing.
    assert_eq!(remove(b), Ok(()));
    assert_eq!(remove(b), Err(MenuError::Unknown(b)));
    fake.decide();
    fake.update_help();
    assert!(fake.log().save_writes.is_empty());
    assert_eq!(fake.log().help.last().map(String::as_str), Some(""));
    fake.as_module(1);
    assert_eq!(remove_all(GAME_XIII_2), 1);
    assert_eq!(remove_all(GAME_XIII_2), 0);
    assert_eq!(fake.open_menu(14).len(), 14);
    let id = MenuId {
        id: 0x1234,
        game: 2,
    };
    assert!(MenuError::Unknown(id).to_string().contains("0x1234"));
}

#[test]
fn a_full_list_and_a_panicking_entry_are_contained() {
    let fake = FakeGame::new(GAME_XIII);
    let fh = fake.host();
    let host = live(&fh);
    add_main_entry(
        &host,
        &Entry {
            label: "Boom",
            help: "",
            on_select: boom,
        },
    )
    .unwrap();
    assert_eq!(fake.open_menu(16).len(), 16);
    assert!(FakeHost::logged("the list is full (16 rows); entry 0x1000"));
    fake.open_menu(10);
    fake.select(10);
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    fake.decide();
    std::panic::set_hook(hook);
    assert!(fake.log().save_writes.is_empty());
    // Malformed events are ignored.
    unsafe { dispatch(core::ptr::null()) };
    let short = Event {
        size: 4,
        id: 0,
        game: 0,
        menu: 0,
        image_base: 0,
        registry: core::ptr::null(),
        user: 0,
    };
    unsafe { dispatch(&short) };
}

#[test]
fn every_check_fails_closed_before_anything_is_written() {
    let entry = |label| Entry {
        label,
        help: "",
        on_select: quiet,
    };
    let fake = FakeGame::new(GAME_XIII);
    let fh = fake.host();
    let host = live(&fh);
    assert_eq!(
        add_main_entry(&host, &entry("")),
        Err(MenuError::Text(TextError::Empty))
    );
    let bad_help = Entry {
        label: "x",
        help: "\u{1}",
        on_select: quiet,
    };
    assert_eq!(
        add_main_entry(&host, &bad_help),
        Err(MenuError::Text(TextError::NotPrintable))
    );
    let p = fake.profile();

    // Another build: the identity differs.
    fake.poke(0x118, &[0, 0, 0, 0]);
    let e = add_main_entry(&host, &entry("x")).unwrap_err();
    assert_eq!(
        e,
        MenuError::Site {
            name: "PE TimeDateStamp",
            rva: 0x118,
            problem: Problem::Bytes
        }
    );
    assert!(e.to_string().contains("only the Steam builds"));
    fake.poke(0x118, &[0x57, 0x8a, 0x5c, 0x54]);

    // A global load that does not address the expected global.
    let ptr = p.pointers[0];
    fake.poke(ptr.rva + 2, &[0, 0, 0, 0]);
    assert!(matches!(
        add_main_entry(&host, &entry("x")),
        Err(MenuError::Site {
            problem: Problem::Bytes,
            ..
        })
    ));
    let address = (GAME_BASE as u32 + ptr.target).to_le_bytes();
    fake.poke(ptr.rva + 2, &address);
    fake.poke(ptr.rva, &[0x90, 0x90]);
    assert!(add_main_entry(&host, &entry("x")).is_err());
    fake.poke(ptr.rva, ptr.prefix);

    // Another mod already patched a site.
    for (rva, retail) in [
        (p.append.rva, p.append.retail().to_vec()),
        (p.decide.rva, p.decide.retail().to_vec()),
    ] {
        fake.poke(rva, &[0xe8, 1, 2, 3, 4]);
        assert!(matches!(
            add_main_entry(&host, &entry("x")),
            Err(MenuError::Site {
                problem: Problem::Bytes,
                ..
            })
        ));
        fake.poke(rva, &retail);
    }
    let slot = fake.bytes(p.help.rva, 4);
    fake.poke(p.help.rva, &[1, 2, 3, 4]);
    assert!(add_main_entry(&host, &entry("x")).is_err());
    fake.poke(p.help.rva, &slot);

    // Services.
    fake.fail_registry(true);
    assert_eq!(
        add_main_entry(&host, &entry("x")),
        Err(MenuError::Registry(RegistryError::Section))
    );
    fake.fail_registry(false);
    fake.fail_pin(true);
    assert_eq!(add_main_entry(&host, &entry("x")), Err(MenuError::Pin));
    fake.fail_pin(false);
    assert_eq!(fake.log().writes, 0);

    // A failed write restores what was written.
    fake.fail_write(Some(2));
    let e = add_main_entry(&host, &entry("x")).unwrap_err();
    assert!(matches!(e, MenuError::Patch { .. }));
    assert!(e.to_string().contains("patch write failed"));
    assert_eq!(fake.bytes(p.append.rva, 5), p.append.retail());
    assert_eq!(fake.bytes(p.decide.rva, 5), p.decide.retail());
    fake.fail_write(None);
    add_main_entry(&host, &entry("x")).unwrap();

    // A later unit refuses when the owner's patches were replaced.
    fake.as_module(2);
    fake.poke(p.decide.rva, &p.decide.retail());
    assert!(matches!(
        add_main_entry(&host, &entry("y")),
        Err(MenuError::Site { .. })
    ));
    fake.fail_pin(true);
    let detours = fake.registry().lock().detours;
    let owned = profiles::call_bytes(GAME_BASE as u32 + p.decide.rva, detours[1] as u32);
    fake.poke(p.decide.rva, &owned);
    assert_eq!(add_main_entry(&host, &entry("y")), Err(MenuError::Pin));
}

#[test]
fn foreign_detours_at_called_functions_are_accepted_and_games_are_checked() {
    let add_item = GAME_BASE + profiles::XIII_STEAM.add_item as usize;
    let memory = FakeMemory {
        executable: vec![(0x6000_0000, 0x100)],
        dwords: vec![],
    };
    let fake = FakeGame::with_memory(GAME_XIII, memory);
    let jmp = (0x6000_0010u32)
        .wrapping_sub(add_item as u32 + 5)
        .to_le_bytes();
    fake.poke(
        profiles::XIII_STEAM.add_item,
        &[0xe9, jmp[0], jmp[1], jmp[2], jmp[3]],
    );
    let fh = fake.host();
    assert!(add_main_entry(&live(&fh), &HELLO).is_ok());

    // The help slot lies past the image end.
    let mut fh = fake.host();
    fh.context_mut().game_size = 0x70_0000;
    let e = add_main_entry(&live(&fh), &HELLO).unwrap_err();
    assert!(matches!(
        e,
        MenuError::Site {
            problem: Problem::OutsideImage,
            rva: 0x00d5_4ae8,
            ..
        }
    ));

    // An image too small for the called functions.
    let mut fh = fake.host();
    fh.context_mut().game_size = 0x1000;
    let e = add_main_entry(&live(&fh), &HELLO).unwrap_err();
    assert!(matches!(
        e,
        MenuError::Site {
            problem: Problem::OutsideImage,
            ..
        }
    ));
    drop(fake);

    let mut fh = FakeHost::new(GAME_XIII);
    fh.context_mut().game = 9;
    let host = live(&fh);
    let fake = FakeGame::new(GAME_XIII);
    assert_eq!(
        add_main_entry(&host, &HELLO),
        Err(MenuError::UnsupportedGame(9))
    );
    assert!(MenuError::UnsupportedGame(9).to_string().contains("game 9"));
    // The table already belongs to XIII.
    drop(fake);
    let lr = FakeGame::new(GAME_LR);
    let fh = lr.host();
    {
        let mut t = lr.registry().lock();
        t.prepare(GAME_XIII).unwrap();
    }
    assert_eq!(
        add_main_entry(&live(&fh), &HELLO),
        Err(MenuError::Registry(RegistryError::Game(GAME_XIII)))
    );
    assert!(
        MenuError::Registry(RegistryError::Section)
            .to_string()
            .contains("mapped")
    );
    assert!(MenuError::Text(TextError::Bar).to_string().contains("'|'"));
    assert!(MenuError::Pin.to_string().contains("pinned"));
    assert!(MenuError::NotNative.to_string().contains("inside the game"));
}

#[test]
fn outside_the_game_without_a_fake_nothing_happens() {
    let fh = FakeHost::new(GAME_XIII);
    let host = live(&fh);
    let id = MenuId {
        id: FIRST_ID,
        game: GAME_XIII,
    };
    if cfg!(all(windows, target_arch = "x86")) {
        return;
    }
    assert_eq!(add_main_entry(&host, &HELLO), Err(MenuError::NotNative));
    assert_eq!(set_help(id, "x"), Err(MenuError::NotNative));
    assert_eq!(remove(id), Err(MenuError::NotNative));
    assert_eq!(remove_all(GAME_XIII), 0);
    let selected = Selected {
        id,
        menu: 0,
        base: 0,
        registry: Box::leak(Box::new(Registry::new())),
    };
    // SAFETY: reading the opaque value does not dereference the fake address.
    assert_eq!(unsafe { selected.native_menu_object() }, 0);
    assert_eq!(selected.show_message("x"), Err(MenuError::NotNative));
    assert_eq!(selected.set_help("x"), Err(MenuError::Unknown(id)));
    let unknown = Selected {
        id: MenuId {
            id: FIRST_ID,
            game: 9,
        },
        ..selected
    };
    assert_eq!(
        unknown.show_message("x"),
        Err(MenuError::UnsupportedGame(9))
    );
}

#[test]
fn settings_rows_are_refused_in_every_game() {
    let id = SettingId {
        id: FIRST_SETTING_ID,
        game: crate::abi::GAME_LR,
    };
    assert_eq!(
        (id.value(), id.game()),
        (FIRST_SETTING_ID, crate::abi::GAME_LR)
    );
    assert_eq!(
        set_setting_help(id, "Help."),
        Err(MenuError::UnknownSetting(id))
    );
    assert_eq!(remove_setting(id), Err(MenuError::UnknownSetting(id)));
    assert_eq!(
        MenuError::UnknownSetting(id).to_string(),
        "no setting 0x2000 of this unit"
    );
    let row = Setting {
        label: "Loud",
        help: "",
        kind: SettingKind::Toggle,
        get: || 0,
        set: |_| {},
    };
    for game in [
        crate::abi::GAME_XIII,
        crate::abi::GAME_XIII_2,
        crate::abi::GAME_LR,
    ] {
        let fake = crate::testing::FakeHost::new(game);
        let host = unsafe { Host::from_raw(fake.context()) }.unwrap();
        assert_eq!(
            add_setting(&host, &row),
            Err(MenuError::SettingsProvider { game })
        );
        assert_eq!(setting_capacity(game), None);
    }
    let fake = crate::testing::FakeHost::new(9);
    let host = unsafe { Host::from_raw(fake.context()) }.unwrap();
    assert_eq!(add_setting(&host, &row), Err(MenuError::UnsupportedGame(9)));
    assert_eq!(
        KindError::Range.to_string(),
        "a range needs min <= max and step >= 1"
    );
    assert_eq!(
        KindError::Choices { count: 0 }.to_string(),
        "a choice needs 1..=8 texts, not 0"
    );
    assert_eq!(
        MenuError::Kind(KindError::ChoiceText(TextError::Bar)).to_string(),
        "a choice text: a notice text cannot contain '|'"
    );
}
