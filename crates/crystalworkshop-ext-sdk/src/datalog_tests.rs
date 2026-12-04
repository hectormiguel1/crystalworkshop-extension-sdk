//! Unit tests: every shared case of `tests/support/datalog_cases.rs`, plus
//! the checks of the patch set and the section layout.
#[allow(dead_code)]
mod cases {
    include!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/support/datalog_cases.rs"
    ));
}

macro_rules! cases {
    ($($name:ident),* $(,)?) => {$(
        #[test]
        fn $name() {
            cases::$name();
        }
    )*};
}

cases!(
    registration_rules,
    refused_entries_are_logged,
    unlock_lock_and_close,
    decisions_answer_only_registered_entries,
    page_names_parse_strictly,
    the_adapter_keeps_state_per_slot,
    retail_and_the_owners_patches_pass,
    foreign_bytes_fail_closed,
    other_games_are_unsupported,
    pin_section_and_write_failures_write_nothing,
    a_mod_page_unlock_shows_new_and_the_notice,
    two_units_share_the_patches,
    a_second_claim_on_15_is_refused,
    pages_reveal_in_key_order,
    loading_a_slot_restores_its_pages,
    a_new_game_clears,
    debug_and_unregistered_names_stay_retail,
    category_8_never_lights_events,
    reading_clears_new,
    a_missing_record_turns_its_entry_off,
    native_unlocks_post_the_notice,
    shutdown_removes_the_units_entries,
    errors_read_well,
    without_the_unit_the_datalog_is_retail,
);

#[test]
fn every_case_is_listed_once() {
    let mut names: Vec<&str> = cases::CASES.iter().map(|c| c.0).collect();
    let n = names.len();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), n);
    assert_eq!(n, 24);
}

#[test]
fn book_refuses_entries_beyond_its_save_capacity() {
    use super::{Category, Entry, SLOTS, registry::Refusal};
    use crate::testing::{FakeDatalog, FakeHost};

    let game = FakeDatalog::new();
    let mut entries = vec![Entry {
        record: "atc_bad",
        category: Category::Retail(7),
        clip: 0,
        pages: 1,
    }];
    for i in 0..=SLOTS {
        let record = Box::leak(format!("atc_cap{i}").into_boxed_str());
        entries.push(cases::own(record, 9, i as u8));
    }
    let last = entries[SLOTS].record;
    let overflow = entries[SLOTS + 1].record;
    let book = cases::book("test.capacity", entries);
    let opened = game.open_book(book).unwrap();

    assert_eq!(opened.entries, SLOTS);
    assert_eq!(
        opened.refused,
        vec![("atc_bad", Refusal::Category(7)), (overflow, Refusal::Full)]
    );
    assert_eq!(book.pages(last), Some(0));
    assert_eq!(book.pages(overflow), None);
    assert!(FakeHost::logged(&format!(
        "entry {overflow} refused: your book or the shared Datalog table is full"
    )));
}

#[test]
fn the_patch_set_is_21_places_with_verified_retail_bytes() {
    use super::profiles::{XIII_STEAM, call};
    use crate::image::Image;
    let image = Image {
        base: 0x40_0000,
        size: 0x251_9000,
    };
    let list = super::patches(&XIII_STEAM, image, &[0x1234_5678; call::COUNT], 0x0bad_f00d);
    assert_eq!(list.len(), 21);
    // Every call's retail bytes are the ones read from the retail executable.
    let read: [(u32, [u8; 5]); 17] = [
        (0x0055_9f7e, [0xe8, 0xdd, 0x17, 0x00, 0x00]),
        (0x0075_d626, [0xe8, 0x35, 0xe1, 0xdf, 0xff]),
        (0x0075_d74a, [0xe8, 0x01, 0x11, 0x00, 0x00]),
        (0x0075_d89d, [0xe8, 0x4e, 0x11, 0x00, 0x00]),
        (0x0055_b24b, [0xe8, 0xa0, 0x37, 0x20, 0x00]),
        (0x0055_b431, [0xe8, 0xba, 0x35, 0x20, 0x00]),
        (0x0055_ddd5, [0xe8, 0xe6, 0x0b, 0x00, 0x00]),
        (0x0055_ddbb, [0xe8, 0x00, 0x0c, 0x00, 0x00]),
        (0x0055_de26, [0xe8, 0x65, 0xe7, 0x1f, 0x00]),
        (0x0055_e21a, [0xe8, 0x71, 0xe3, 0x1f, 0x00]),
        (0x0075_c676, [0xe8, 0x15, 0xff, 0xff, 0xff]),
        (0x005e_57d3, [0xe8, 0x68, 0x6e, 0x17, 0x00]),
        (0x0055_9c9e, [0xe8, 0x2d, 0xf5, 0xff, 0xff]),
        (0x0061_adda, [0xe8, 0x51, 0xec, 0xff, 0xff]),
        (0x0061_d1e6, [0xe8, 0x45, 0xc8, 0xff, 0xff]),
        (0x007e_5fba, [0xe8, 0xb1, 0x77, 0xf7, 0xff]),
        (0x007e_5e0c, [0xe8, 0x3f, 0x78, 0xf7, 0xff]),
    ];
    for ((name, (rva, new, old)), (want_rva, want)) in list.iter().zip(read) {
        assert_eq!((*rva, old.as_slice()), (want_rva, &want[..]), "{name}");
        assert_eq!(new[0], 0xe8, "{name}");
        let rel = u32::from_le_bytes([new[1], new[2], new[3], new[4]]);
        assert_eq!(0x40_0000u32 + rva + 5 + rel, 0x1234_5678, "{name}");
    }
    let (_, (rva, new, old)) = &list[17];
    assert_eq!(
        (*rva, new.as_slice(), old.as_slice()),
        (
            0x0055_dd2a,
            &0x0bad_f00du32.to_le_bytes()[..],
            &[0xb8, 0xb9, 0x14, 0x01][..]
        )
    );
    let bytes: Vec<(u32, u8, u8)> = list[18..]
        .iter()
        .map(|(_, (r, n, o))| (*r, n[0], o[0]))
        .collect();
    assert_eq!(
        bytes,
        [
            (0x0055_dd1d, 0x10, 0x0d),
            (0x0055_dda0, 0xff, 0x09),
            (0x0055_e20a, 0x10, 0x0e)
        ]
    );
}

#[test]
fn the_section_layout_is_fixed() {
    use super::registry::{Record, Section, Table};
    assert_eq!(super::registry::MAGIC, 0x4c44_5357);
    assert_eq!(super::registry::LAYOUT, 1);
    #[cfg(target_pointer_width = "32")]
    assert_eq!(
        (
            size_of::<Record>(),
            size_of::<Table>(),
            size_of::<Section>()
        ),
        (28, 3756, 3760)
    );
    #[cfg(target_pointer_width = "64")]
    assert_eq!(
        (
            size_of::<Record>(),
            size_of::<Table>(),
            size_of::<Section>()
        ),
        (32, 4360, 4368)
    );
}

/// The redirects with their retail conventions, in the i686 process (Wine):
/// a fake owner whose "retail" targets are this test's functions.
#[cfg(all(windows, target_arch = "x86"))]
mod native_ffi {
    use super::super::native::{self, Live};
    use super::super::profiles::{Profile, XIII_STEAM, call, save};
    use super::super::registry::{READ, Section};
    use super::super::{Owner, Process};
    use crate::image::Image;
    use std::sync::Mutex;

    type IsOpen = unsafe extern "thiscall" fn(usize, u32, u32) -> u32;
    type OpenWrite = unsafe extern "thiscall" fn(usize, u32, u32, u32) -> u32;
    type SetBit = unsafe extern "thiscall" fn(usize, u32, u32);
    type Any = unsafe extern "thiscall" fn(usize) -> u32;
    type HasNew = unsafe extern "thiscall" fn(usize, u32) -> u32;
    type Format = unsafe extern "C" fn(*mut u8, u32, usize, u32) -> *mut u8;
    type SetName = unsafe extern "C" fn(*const [u8; 16], u32) -> u32;
    type GetName = unsafe extern "C" fn(*const [u8; 16]) -> u32;
    type Marker = unsafe extern "thiscall" fn(usize, u32);
    type Pair = unsafe extern "C" fn(*mut [usize; 2], *const [u8; 16]) -> *mut [usize; 2];

    static CALLS: Mutex<Vec<(&'static str, [usize; 4])>> = Mutex::new(Vec::new());
    static SAVE: [u8; 0x200] = [0; 0x200];
    static SAVE_PTR: Mutex<usize> = Mutex::new(0);
    static RECORD: [u32; 8] = [0, 0, 0, 0, 0, 5 | (14 << 4), 0, 0];

    fn log(name: &'static str, args: [usize; 4]) {
        CALLS.lock().unwrap().push((name, args));
    }
    fn take() -> Vec<(&'static str, [usize; 4])> {
        core::mem::take(&mut *CALLS.lock().unwrap())
    }

    unsafe extern "thiscall" fn r_is_open(s: usize, c: u32, i: u32) -> u32 {
        log("is_open", [s, c as usize, i as usize, 0]);
        7
    }
    unsafe extern "thiscall" fn r_open_write(s: usize, c: u32, i: u32, o: u32) -> u32 {
        log("open_write", [s, c as usize, i as usize, o as usize]);
        9
    }
    unsafe extern "thiscall" fn r_set_bit(b: usize, i: u32, v: u32) {
        log("set_bit", [b, i as usize, v as usize, 0]);
    }
    unsafe extern "thiscall" fn r_any(b: usize) -> u32 {
        log("any", [b, 0, 0, 0]);
        5
    }
    unsafe extern "thiscall" fn r_has_new(s: usize, c: u32) -> u32 {
        log("has_new", [s, c as usize, 0, 0]);
        0
    }
    unsafe extern "C" fn r_format(out: *mut u8, size: u32, pair: usize, page: u32) -> *mut u8 {
        log("format", [out as usize, size as usize, pair, page as usize]);
        unsafe { *out = b'0' + page as u8 };
        unsafe { *out.add(1) = 0 };
        out
    }
    unsafe extern "C" fn r_set_name(n: *const [u8; 16], o: u32) -> u32 {
        log("set_name", [n as usize, o as usize, 0, 0]);
        3
    }
    unsafe extern "C" fn r_get_name(n: *const [u8; 16]) -> u32 {
        log("get_name", [n as usize, 0, 0, 0]);
        4
    }
    unsafe extern "thiscall" fn r_marker(item: usize, show: u32) {
        log("marker", [item, show as usize, 0, 0]);
    }
    unsafe extern "C" fn r_pair(out: *mut [usize; 2], name: *const [u8; 16]) -> *mut [usize; 2] {
        let name = unsafe { &*name };
        let found = crate::ui::name_bytes(name) == b"e5";
        unsafe { *out = [0, if found { RECORD.as_ptr() as usize } else { 0 }] };
        out
    }

    /// A caller frame like `AutoClipMenu_SetupClipListItem`'s: cat at
    /// `[ebp-0x24]`, idx `[ebp-0x30]`, show `[ebp-0x1c]`; returns the local
    /// show after the call.
    #[unsafe(naked)]
    unsafe extern "C" fn setup_item(
        bridge: usize,
        item: usize,
        cat: u32,
        idx: u32,
        show: u32,
    ) -> u32 {
        core::arch::naked_asm!(
            "push ebp",
            "mov ebp, esp",
            "sub esp, 0x60",
            "mov eax, dword ptr [ebp+16]",
            "mov dword ptr [ebp-0x24], eax",
            "mov eax, dword ptr [ebp+20]",
            "mov dword ptr [ebp-0x30], eax",
            "mov eax, dword ptr [ebp+24]",
            "mov dword ptr [ebp-0x1c], eax",
            "push eax",
            "mov ecx, dword ptr [ebp+12]",
            "call dword ptr [ebp+8]",
            "mov eax, dword ptr [ebp-0x1c]",
            "mov esp, ebp",
            "pop ebp",
            "ret",
        )
    }

    fn profile() -> &'static Profile {
        let mut p = XIII_STEAM;
        let targets: [usize; call::COUNT] = [
            r_is_open as IsOpen as usize,
            r_is_open as IsOpen as usize,
            r_open_write as OpenWrite as usize,
            r_set_bit as SetBit as usize,
            r_set_bit as SetBit as usize,
            r_set_bit as SetBit as usize,
            r_any as Any as usize,
            r_any as Any as usize,
            r_has_new as HasNew as usize,
            r_has_new as HasNew as usize,
            r_has_new as HasNew as usize,
            r_any as Any as usize,
            r_marker as Marker as usize,
            r_format as Format as usize,
            r_format as Format as usize,
            r_set_name as SetName as usize,
            r_get_name as GetName as usize,
        ];
        for (c, t) in p.calls.iter_mut().zip(targets) {
            c.target = t as u32;
        }
        p.save_global = (&*SAVE_PTR.lock().unwrap() as *const usize) as u32;
        p.record_pair = r_pair as Pair as usize as u32;
        Box::leak(Box::new(p))
    }

    #[test]
    fn the_redirects_keep_the_retail_conventions() {
        let save = SAVE.as_ptr() as usize;
        *SAVE_PTR.lock().unwrap() = save;
        let section: &'static Section = Box::leak(Box::new(Section::new()));
        {
            let mut t = section.lock();
            t.register(1, "e5", 5, false, 14, 5).unwrap();
            t.register(1, "e15", 15, true, 3, 2).unwrap();
            t.register(1, "gone", 6, false, 50, 1).unwrap();
        }
        Live.adopt(Owner {
            profile: profile(),
            base: 0,
            table: section,
            host: None,
        });
        let d = native::detours();
        unsafe {
            let is_open: IsOpen = core::mem::transmute(d[call::IS_OPEN_COLLECT]);
            assert_eq!(is_open(save, 5, 14), 0);
            assert_eq!(is_open(save, 4, 78), 0, "carry");
            assert_eq!(is_open(save, 5, 13), 7);
            assert_eq!(take(), [("is_open", [save, 5, 13, 0])]);
            let open: OpenWrite = core::mem::transmute(d[call::OPEN_WRITE]);
            assert_eq!(open(save, 5, 14, 1), 1);
            assert_eq!(open(save, 5, 14, 1), 0);
            assert_eq!(open(save, 5, 13, 1), 9);
            assert_eq!(take(), [("open_write", [save, 5, 13, 1])]);
            let locked: IsOpen = core::mem::transmute(d[call::IS_OPEN_LOCKED]);
            assert_eq!(locked(save, 5, 14), 1);
            let read: SetBit = core::mem::transmute(d[call::READ_DETAIL]);
            let bits = save + save::READ + 5 * save::GROUP;
            read(bits, 14, 1);
            assert!(take().is_empty());
            assert_ne!(section.lock().records[0].flags & READ, 0);
            read(bits, 13, 1);
            assert_eq!(take(), [("set_bit", [bits, 13, 1, 0])]);
            // The first row resolves: "gone" has no game record.
            let row: Any = core::mem::transmute(d[call::ROW_VISIBLE]);
            assert_eq!(
                row(save + save::OPEN + 15 * save::GROUP),
                0,
                "SDK only for 15"
            );
            assert_eq!(row(save + save::OPEN + 5 * save::GROUP), 1);
            assert_eq!(row(save + save::OPEN + 6 * save::GROUP), 5);
            assert_eq!(
                take(),
                [("any", [save + save::OPEN + 6 * save::GROUP, 0, 0, 0])]
            );
            assert!(!section.lock().records[2].live(), "resolved off");
            let new: HasNew = core::mem::transmute(d[call::CATEGORY_NEW_BUILD]);
            assert_eq!(new(save, 15), 0);
            assert_eq!(new(save, 3), 0);
            assert_eq!(take(), [("has_new", [save, 3, 0, 0])]);
            let pause: Any = core::mem::transmute(d[call::PAUSE_NEW]);
            assert_eq!(pause(save), 5);
            assert_eq!(take(), [("any", [save, 0, 0, 0])]);
            // Entry NEW through the naked bridge: the local follows.
            let bridge = d[call::ENTRY_NEW];
            assert_eq!(setup_item(bridge, 0x1234, 5, 14, 1), 0, "read: no badge");
            assert_eq!(setup_item(bridge, 0x1234, 5, 13, 1), 1, "the game's own");
            assert_eq!(
                take(),
                [("marker", [0x1234, 0, 0, 0]), ("marker", [0x1234, 1, 0, 0])]
            );
            // Page keys: pages 2 and 4 unlocked → keys 2, 4, then none.
            section.lock().records[0].mask = 0b1010;
            let key: Format = core::mem::transmute(d[call::PAGE_KEY_DETAIL]);
            let pair = [0usize, RECORD.as_ptr() as usize];
            let mut out = [0u8; 16];
            key(out.as_mut_ptr(), 16, pair.as_ptr() as usize, 1);
            assert_eq!(&out[..2], b"2\0");
            key(out.as_mut_ptr(), 16, pair.as_ptr() as usize, 2);
            assert_eq!(&out[..2], b"4\0");
            key(out.as_mut_ptr(), 16, pair.as_ptr() as usize, 3);
            assert_eq!(&out[..12], b"$_wsdk_none\0");
            let other = [0usize; 2];
            key(out.as_mut_ptr(), 16, other.as_ptr() as usize, 3);
            assert_eq!(&out[..2], b"3\0");
            take();
            let set: SetName = core::mem::transmute(d[call::SET_BY_NAME]);
            let get: GetName = core::mem::transmute(d[call::GET_BY_NAME]);
            let e5_1 = crate::ui::name16(b"e5#1");
            let plain = crate::ui::name16(b"e5");
            assert_eq!(set(&e5_1, 1), 1);
            assert_eq!(get(&e5_1), 1);
            assert_eq!(set(&plain, 1), 3);
            assert_eq!(get(&plain), 4);
            assert_eq!(take().len(), 2);
        }
        // The live section: one per game in the process.
        let a = native::view(1).unwrap() as *const Section;
        let b = std::thread::spawn(|| native::view(1).unwrap() as *const Section as usize)
            .join()
            .unwrap();
        assert_eq!(a as usize, b);
        assert!(native::view(4).is_err());
        assert_ne!(Live.module(), 0);
        assert!(Live.pin());
        let mut buf = [0u8; 8];
        let image = Image {
            base: buf.as_mut_ptr() as usize,
            size: 8,
        };
        assert!(Live.write(image, 2, &[1, 2]));
        let mut back = [0u8; 2];
        assert!(Live.read(image, 2, &mut back));
        assert_eq!(back, [1, 2]);
        assert!(!Live.read(image, 7, &mut back));
    }
}
