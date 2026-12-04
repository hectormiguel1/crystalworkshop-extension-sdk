// Shared hub cases: the unit tests (`src/hub_tests.rs`, through
// `include!`) and the Cucumber steps (`tests/steps/hub.rs`) run each one.
use core::ffi::c_void;
use core::sync::atomic::{AtomicUsize, Ordering};
use crystalworkshop_ext_sdk::hooks::HookFailure;
use crystalworkshop_ext_sdk::hub::*;
use crystalworkshop_ext_sdk::image::Image;
use crystalworkshop_ext_sdk::shared::SectionError;
use crystalworkshop_ext_sdk::sites::{Problem, Site, SiteKind};
use crystalworkshop_ext_sdk::testing::{FakeImage, FakeMemory};
use std::cell::RefCell;

pub const CASES: &[(&str, fn())] = &[
    (
        "the_first_unit_installs_and_a_second_one_chains",
        the_first_unit_installs_and_a_second_one_chains,
    ),
    (
        "nobody_answers_and_the_original_runs",
        nobody_answers_and_the_original_runs,
    ),
    ("exclusive_keys_and_capacity", exclusive_keys_and_capacity),
    (
        "every_point_record_can_be_taken",
        every_point_record_can_be_taken,
    ),
    (
        "unload_order_keeps_the_survivor_working",
        unload_order_keeps_the_survivor_working,
    ),
    ("a_stale_owner_is_replaced", a_stale_owner_is_replaced),
    (
        "foreign_bytes_and_another_layout_fail_closed",
        foreign_bytes_and_another_layout_fail_closed,
    ),
    (
        "a_unit_that_cannot_be_pinned_installs_nothing",
        a_unit_that_cannot_be_pinned_installs_nothing,
    ),
    (
        "the_live_table_matches_target",
        the_live_table_matches_target,
    ),
    (
        "points_have_names_and_errors_read_well",
        points_have_names_and_errors_read_well,
    ),
    ("the_layout_is_fixed", the_layout_is_fixed),
];

pub const BASE: usize = 0x40_0000;
pub const IMAGE: Image = Image {
    base: BASE,
    size: 0x10_0000,
};
pub const BYTES: [u8; 8] = [0x55, 0x8b, 0xec, 0x8b, 0x45, 0x1c, 0x50, 0x8b];
pub const POINT: Point = Point {
    id: points::GATEWAY,
    site: Site {
        name: "Test_Function",
        rva: 0x1000,
        bytes: &BYTES,
        kind: SiteKind::Hook,
    },
};
pub const A: usize = 0x1000_0000;
pub const B: usize = 0x2000_0000;
pub const DETOUR_A: usize = 0x1000_1000;
pub const DETOUR_B: usize = 0x2000_1000;

thread_local! {
    static PINS: AtomicUsize = const { AtomicUsize::new(0) };
}
pub fn pins() -> usize {
    PINS.with(|p| p.load(Ordering::Relaxed))
}
pub fn pin() -> bool {
    PINS.with(|p| p.fetch_add(1, Ordering::Relaxed));
    true
}
pub fn no_pin() -> bool {
    false
}

pub fn table() -> &'static Hub {
    Box::leak(Box::new(Hub::new()))
}

pub fn retail() -> FakeImage {
    let code = FakeImage::new();
    code.put(POINT.site.rva, &BYTES);
    code
}

/// What MinHook writes at the entry: `jmp detour`.
pub fn hook(code: &FakeImage, detour: usize) {
    let at = BASE + POINT.site.rva as usize;
    let rel = (detour as u32).wrapping_sub(at as u32 + 5);
    let mut jmp = [0xe9, 0, 0, 0, 0];
    jmp[1..].copy_from_slice(&rel.to_le_bytes());
    code.put(POINT.site.rva, &jmp);
}

thread_local! {
    static CALLS: RefCell<Vec<(usize, u32)>> = const { RefCell::new(Vec::new()) };
}

/// Records `(user, *args)`; answers `user >> 8` unless `user & 1` (declines).
pub unsafe extern "C" fn dispatch(args: *const c_void, user: usize, answer: *mut i32) -> i32 {
    let value = unsafe { *(args as *const u32) };
    CALLS.with(|c| c.borrow_mut().push((user, value)));
    if user & 1 == 1 {
        return 0;
    }
    unsafe { *answer = (user >> 8) as i32 };
    1
}

pub fn calls() -> Vec<(usize, u32)> {
    CALLS.with(|c| core::mem::take(&mut *c.borrow_mut()))
}

pub fn offer(unit: &Unit, key: u32) -> Option<i32> {
    let args = 77u32;
    // SAFETY: the test dispatch reads one u32.
    unsafe { unit.offer(points::GATEWAY, key, &args as *const u32 as *const c_void) }
}

pub fn the_first_unit_installs_and_a_second_one_chains() {
    let t = table();
    let (a, b) = (Unit::new(t, A, 1, pin), Unit::new(t, B, 1, pin));
    let code = retail();
    let before = pins();
    let claim = a
        .claim(&POINT, IMAGE, &code, &FakeMemory::default())
        .unwrap();
    assert_eq!(claim.role(), Role::Install);
    assert_eq!(claim.target(), BASE + 0x1000);
    assert_eq!(claim.replaced(), 0);
    assert_eq!(
        a.subscribe(points::GATEWAY, 1, true, dispatch, 0x100),
        Err(HubError::NotInstalled(points::GATEWAY)),
        "nothing dispatches before the owner commits"
    );
    assert_eq!(claim.commit(DETOUR_A, 0), Err(HubError::Trampoline));
    claim.commit(DETOUR_A, 0xaaaa).unwrap();
    hook(&code, DETOUR_A);
    let record = a.record(points::GATEWAY).unwrap().unwrap();
    assert_eq!(
        (
            record.owner,
            record.target,
            record.detour,
            record.trampoline
        ),
        (A, BASE + 0x1000, DETOUR_A, 0xaaaa)
    );
    assert_eq!(a.trampoline(points::GATEWAY), 0xaaaa);
    a.subscribe(points::GATEWAY, 0, false, dispatch, 0x101)
        .unwrap();
    // The second unit sees exactly the owner's detour: it only registers.
    let chained = b
        .claim(&POINT, IMAGE, &code, &FakeMemory::default())
        .unwrap();
    assert_eq!(chained.role(), Role::Chained);
    assert_eq!(
        chained.commit(DETOUR_B, 0xbbbb),
        Err(HubError::Owned {
            point: points::GATEWAY,
            owner: A
        })
    );
    b.subscribe(points::GATEWAY, 0, false, dispatch, 0x200)
        .unwrap();
    b.subscribe(points::GATEWAY, 9, false, dispatch, 0x900)
        .unwrap();
    // The owner claims again: nothing to install.
    let again = a
        .claim(&POINT, IMAGE, &code, &FakeMemory::default())
        .unwrap();
    assert_eq!(again.role(), Role::Owned);
    // Each claim that installs or chains and each subscription pins.
    assert_eq!(pins() - before, 5, "both units pinned");
    // Registration order; A declines, so B answers; key 9 also offered B's
    // keyed handler, but B's catch-all answered first.
    assert_eq!(offer(&a, 9), Some(2));
    assert_eq!(calls(), [(0x101, 77), (0x200, 77)]);
    assert_eq!(offer(&b, 5), Some(2));
    assert_eq!(
        calls(),
        [(0x101, 77), (0x200, 77)],
        "key 9 is not offered key 5"
    );
    assert_eq!(a.subscribers(points::GATEWAY).unwrap().len(), 3);
}

pub fn nobody_answers_and_the_original_runs() {
    let t = table();
    let a = Unit::new(t, A, 1, pin);
    let code = retail();
    let claim = a
        .claim(&POINT, IMAGE, &code, &FakeMemory::default())
        .unwrap();
    claim.commit(DETOUR_A, 0xaaaa).unwrap();
    assert_eq!(offer(&a, 1), None, "no subscriber");
    a.subscribe(points::GATEWAY, 1, true, dispatch, 0x101)
        .unwrap();
    assert_eq!(offer(&a, 1), None, "a declining subscriber");
    assert_eq!(offer(&a, 2), None, "another key");
    assert_eq!(calls(), [(0x101, 77)]);
    assert_eq!(a.trampoline(points::UI_TEXT_ASSIGN), 0, "an unknown point");
    assert_eq!(a.record(points::UI_TEXT_ASSIGN), Ok(None));
}

pub fn exclusive_keys_and_capacity() {
    let t = table();
    let (a, b) = (Unit::new(t, A, 1, pin), Unit::new(t, B, 1, pin));
    let code = retail();
    a.claim(&POINT, IMAGE, &code, &FakeMemory::default())
        .unwrap()
        .commit(DETOUR_A, 1)
        .unwrap();
    a.subscribe(points::GATEWAY, 7, true, dispatch, 0x100)
        .unwrap();
    assert_eq!(
        b.subscribe(points::GATEWAY, 7, true, dispatch, 0x200),
        Err(HubError::Taken {
            point: points::GATEWAY,
            key: 7
        })
    );
    assert_eq!(
        b.subscribe(points::GATEWAY, 7, false, dispatch, 0x200),
        Err(HubError::Taken {
            point: points::GATEWAY,
            key: 7
        }),
        "an exclusive key is never shared"
    );
    assert_eq!(
        b.subscribe(points::GATEWAY, 0, true, dispatch, 0x200),
        Err(HubError::Key(0)),
        "an exclusive subscription names its key"
    );
    for k in 1..SUBSCRIBERS as u32 {
        b.subscribe(points::GATEWAY, 100 + k, false, dispatch, 0x200)
            .unwrap();
    }
    assert_eq!(
        b.subscribe(points::GATEWAY, 99, false, dispatch, 0x200),
        Err(HubError::Full)
    );
    assert_eq!(a.unsubscribe(points::GATEWAY, 7), 1);
    assert_eq!(a.unsubscribe(points::GATEWAY, 7), 0);
    // A freed record is reused, but the newcomer still runs last.
    b.subscribe(points::GATEWAY, 0, false, dispatch, 0x301)
        .unwrap();
    let subs = a.subscribers(points::GATEWAY).unwrap();
    assert_eq!(subs.last().unwrap().user, 0x301);
    assert!(subs.windows(2).all(|w| w[0].order < w[1].order));
}

pub fn every_point_record_can_be_taken() {
    let t = table();
    let a = Unit::new(t, A, 1, pin);
    for i in 0..POINTS as u32 {
        let site = Site {
            rva: 0x1000 + i * 0x10,
            ..POINT.site
        };
        let point = Point {
            id: 0x100 + i,
            site,
        };
        let code = FakeImage::new();
        code.put(site.rva, &BYTES);
        a.claim(&point, IMAGE, &code, &FakeMemory::default())
            .unwrap()
            .commit(DETOUR_A + i as usize, 1)
            .unwrap();
    }
    let code = retail();
    let claim = a
        .claim(&POINT, IMAGE, &code, &FakeMemory::default())
        .unwrap();
    assert_eq!(claim.commit(DETOUR_A, 1), Err(HubError::Full));
}

pub fn unload_order_keeps_the_survivor_working() {
    // The owner goes first: its records go, the point waits for a new owner.
    let t = table();
    let (a, b) = (Unit::new(t, A, 1, pin), Unit::new(t, B, 1, pin));
    let code = retail();
    a.claim(&POINT, IMAGE, &code, &FakeMemory::default())
        .unwrap()
        .commit(DETOUR_A, 0xaaaa)
        .unwrap();
    hook(&code, DETOUR_A);
    a.subscribe(points::GATEWAY, 1, true, dispatch, 0x100)
        .unwrap();
    assert_eq!(
        b.claim(&POINT, IMAGE, &code, &FakeMemory::default())
            .unwrap()
            .role(),
        Role::Chained
    );
    b.subscribe(points::GATEWAY, 2, true, dispatch, 0x200)
        .unwrap();
    assert_eq!(
        a.release(),
        Released {
            points: 1,
            subscribers: 1
        }
    );
    assert_eq!(
        a.release(),
        Released::default(),
        "a second release does nothing"
    );
    assert_eq!(a.trampoline(points::GATEWAY), 0);
    assert_eq!(offer(&b, 1), None);
    assert_eq!(offer(&b, 2), Some(2), "the survivor still answers");
    // The owner's jump is still there: nobody may stack another hook.
    assert!(matches!(
        b.claim(&POINT, IMAGE, &code, &FakeMemory::default()),
        Err(HubError::Site { .. })
    ));
    // The host removed it: the survivor installs and keeps its record.
    code.put(POINT.site.rva, &BYTES);
    let claim = b
        .claim(&POINT, IMAGE, &code, &FakeMemory::default())
        .unwrap();
    assert_eq!((claim.role(), claim.replaced()), (Role::Install, 0));
    claim.commit(DETOUR_B, 0xbbbb).unwrap();
    assert_eq!(b.trampoline(points::GATEWAY), 0xbbbb);
    assert_eq!(b.subscribers(points::GATEWAY).unwrap().len(), 1);

    // The subscriber goes first: the owner is untouched.
    let t = table();
    let (a, b) = (Unit::new(t, A, 1, pin), Unit::new(t, B, 1, pin));
    let code = retail();
    a.claim(&POINT, IMAGE, &code, &FakeMemory::default())
        .unwrap()
        .commit(DETOUR_A, 0xaaaa)
        .unwrap();
    a.subscribe(points::GATEWAY, 1, true, dispatch, 0x100)
        .unwrap();
    b.subscribe(points::GATEWAY, 2, true, dispatch, 0x200)
        .unwrap();
    assert_eq!(
        b.release(),
        Released {
            points: 0,
            subscribers: 1
        }
    );
    assert_eq!(offer(&a, 2), None);
    assert_eq!(offer(&a, 1), Some(1));
    assert_eq!(a.trampoline(points::GATEWAY), 0xaaaa);
}

pub fn a_stale_owner_is_replaced() {
    // The owner's hook vanished (its init failed and the host removed it).
    let t = table();
    let (a, b) = (Unit::new(t, A, 1, pin), Unit::new(t, B, 1, pin));
    let code = retail();
    a.claim(&POINT, IMAGE, &code, &FakeMemory::default())
        .unwrap()
        .commit(DETOUR_A, 0xaaaa)
        .unwrap();
    let claim = b
        .claim(&POINT, IMAGE, &code, &FakeMemory::default())
        .unwrap();
    assert_eq!((claim.role(), claim.replaced()), (Role::Install, A));
    claim.commit(DETOUR_B, 0xbbbb).unwrap();
    assert_eq!(a.record(points::GATEWAY).unwrap().unwrap().owner, B);
    // A claim taken before someone else committed is refused.
    let late = a
        .claim(&POINT, IMAGE, &code, &FakeMemory::default())
        .unwrap();
    assert_eq!(late.replaced(), B);
    let c = Unit::new(t, 0x3000_0000, 1, pin);
    let first = c
        .claim(&POINT, IMAGE, &code, &FakeMemory::default())
        .unwrap();
    first.commit(0x3000_1000, 0xcccc).unwrap();
    assert_eq!(
        late.commit(DETOUR_A, 0xaaaa),
        Err(HubError::Owned {
            point: points::GATEWAY,
            owner: 0x3000_0000
        })
    );
    // The same unit, whose own hook vanished, installs again.
    let own = c
        .claim(&POINT, IMAGE, &code, &FakeMemory::default())
        .unwrap();
    assert_eq!((own.role(), own.replaced()), (Role::Install, 0x3000_0000));
    own.commit(0x3000_2000, 0xdddd).unwrap();
}

pub fn foreign_bytes_and_another_layout_fail_closed() {
    let t = table();
    let a = Unit::new(t, A, 1, pin);
    // Another build.
    let code = retail();
    code.put(POINT.site.rva + 6, &[0xcc]);
    assert_eq!(
        a.claim(&POINT, IMAGE, &code, &FakeMemory::default()).err(),
        Some(HubError::Site {
            name: "Test_Function",
            rva: 0x1000,
            problem: Problem::Bytes
        })
    );
    // Unreadable or outside the image.
    assert!(matches!(
        a.claim(&POINT, IMAGE, &FakeImage::new(), &FakeMemory::default()),
        Err(HubError::Site {
            problem: Problem::OutsideImage,
            ..
        })
    ));
    let small = Image {
        base: BASE,
        size: 0x1004,
    };
    assert!(matches!(
        a.claim(&POINT, small, &retail(), &FakeMemory::default()),
        Err(HubError::Site {
            problem: Problem::OutsideImage,
            ..
        })
    ));
    // Another component's detour (or an owner of another layout, whose
    // table this unit cannot see): never stacked.
    let code = retail();
    hook(&code, 0x5000_0000);
    let memory = FakeMemory {
        executable: vec![(0x5000_0000, 16)],
        dwords: vec![],
    };
    assert!(matches!(
        a.claim(&POINT, IMAGE, &code, &memory),
        Err(HubError::Site {
            problem: Problem::Occupied { .. },
            ..
        })
    ));
    // A jump that leaves the rest of the entry changed.
    code.put(POINT.site.rva + 6, &[0xcc]);
    assert!(matches!(
        a.claim(&POINT, IMAGE, &code, &memory),
        Err(HubError::Site {
            problem: Problem::Bytes,
            ..
        })
    ));
    // The section of another layout or game.
    let other = table();
    other.lock().header = crystalworkshop_ext_sdk::shared::Header {
        magic: MAGIC,
        layout: LAYOUT + 1,
        size: 99,
        game: 1,
    };
    let u = Unit::new(other, A, 1, pin);
    let layout = HubError::Section(SectionError::Layout {
        magic: MAGIC,
        layout: LAYOUT + 1,
        size: 99,
    });
    assert_eq!(
        u.claim(&POINT, IMAGE, &retail(), &FakeMemory::default())
            .err(),
        Some(layout)
    );
    assert_eq!(
        u.subscribe(points::GATEWAY, 1, true, dispatch, 1),
        Err(layout)
    );
    assert_eq!(u.record(points::GATEWAY), Err(layout));
    assert_eq!(u.subscribers(points::GATEWAY), Err(layout));
    // SAFETY: no subscriber reads it (the section is refused first).
    assert_eq!(
        unsafe { u.offer(points::GATEWAY, 1, core::ptr::null()) },
        None
    );
    assert_eq!(u.trampoline(points::GATEWAY), 0);
    assert_eq!(u.release(), Released::default());
    assert_eq!(u.unsubscribe(points::GATEWAY, 1), 0);
    let xiii2 = Unit::new(t, B, 2, pin);
    a.record(points::GATEWAY).unwrap();
    assert_eq!(
        xiii2.record(points::GATEWAY),
        Err(HubError::Section(SectionError::Game(1)))
    );
}

pub fn a_unit_that_cannot_be_pinned_installs_nothing() {
    let t = table();
    let a = Unit::new(t, A, 1, no_pin);
    let code = retail();
    assert_eq!(
        a.claim(&POINT, IMAGE, &code, &FakeMemory::default()).err(),
        Some(HubError::Pin)
    );
    let b = Unit::new(t, B, 1, pin);
    b.claim(&POINT, IMAGE, &code, &FakeMemory::default())
        .unwrap()
        .commit(DETOUR_B, 1)
        .unwrap();
    assert_eq!(
        a.subscribe(points::GATEWAY, 1, true, dispatch, 1),
        Err(HubError::Pin)
    );
}

pub fn the_live_table_matches_target() {
    #[cfg(not(all(windows, target_arch = "x86")))]
    {
        let a = Unit::live(1).unwrap();
        let b = Unit::live(1).unwrap();
        assert!(core::ptr::eq(a.table(), b.table()));
        assert_ne!(a.module(), 0);
        assert_eq!(a.game(), 1);
        let other = std::thread::spawn(|| Unit::live(1).unwrap().table() as *const Hub as usize)
            .join()
            .unwrap();
        assert_ne!(other, a.table() as *const Hub as usize);
    }
    #[cfg(all(windows, target_arch = "x86"))]
    {
        let a = Unit::live(1).unwrap();
        let b = Unit::live(1).unwrap();
        assert!(core::ptr::eq(a.table(), b.table()));
        assert_ne!(a.module(), 0);
        assert_eq!(a.game(), 1);
        let other = std::thread::spawn(|| Unit::live(1).unwrap().table() as *const Hub as usize)
            .join()
            .unwrap();
        assert_eq!(other, a.table() as *const Hub as usize);
    }
}

pub fn points_have_names_and_errors_read_well() {
    let unit = Unit::new(Box::leak(Box::<Hub>::default()), A, 1, pin);
    assert!(format!("{unit:?}").contains("module: 268435456"));
    // A site too short to carry a jump past its first instruction.
    let short = Point {
        id: points::GATEWAY,
        site: Site {
            bytes: &BYTES[..5],
            ..POINT.site
        },
    };
    let code = FakeImage::new();
    code.put(POINT.site.rva, &BYTES[..5]);
    unit.claim(&short, IMAGE, &code, &FakeMemory::default())
        .unwrap()
        .commit(DETOUR_A, 1)
        .unwrap();
    hook(&code, DETOUR_A);
    assert!(
        unit.claim(&short, IMAGE, &code, &FakeMemory::default())
            .is_err()
    );
    assert_eq!(points::GATEWAY, 0x4741_5445);
    assert_eq!(points::name(points::GATEWAY), Some("party.call_native"));
    assert_eq!(points::name(points::UI_TEXT_ASSIGN), Some("ui.text_assign"));
    assert_eq!(points::name(1), None);
    for (e, text) in [
        (
            HubError::Section(SectionError::Section),
            "could not be mapped",
        ),
        (
            HubError::Unsupported {
                point: points::GATEWAY,
                game: 2,
            },
            "party.call_native is not available for game 2",
        ),
        (
            HubError::Site {
                name: "F",
                rva: 0x10,
                problem: Problem::Bytes,
            },
            "F @ rva 0x00000010",
        ),
        (HubError::Pin, "could not be pinned"),
        (HubError::Full, "full"),
        (
            HubError::Taken {
                point: points::GATEWAY,
                key: fourcc(*b"TUNE"),
            },
            "'TUNE' of party.call_native is taken",
        ),
        (HubError::Key(5), "not a valid key"),
        (
            HubError::NotInstalled(0x9999),
            "point 0x00009999 is not installed",
        ),
        (
            HubError::Owned {
                point: points::GATEWAY,
                owner: 0x1000,
            },
            "already owned by the unit at 0x00001000",
        ),
        (HubError::Trampoline, "no trampoline"),
        (
            HubError::Hook(HookFailure {
                stage: crystalworkshop_ext_sdk::hooks::HookStage::Create,
                target: 1,
                status: -3,
                removed: 0,
                stuck: 0,
            }),
            "hook create failed",
        ),
    ] {
        assert!(e.to_string().contains(text), "{e}");
    }
}

pub fn the_layout_is_fixed() {
    // Units of every SDK release that maps this section must agree.
    #[cfg(target_pointer_width = "32")]
    assert_eq!(size_of::<Hub>(), 4 + 16 + 8 + 16 * 24 + 64 * 28);
    assert_eq!(size_of::<PointRecord>(), 8 + 4 * size_of::<usize>());
    assert_eq!(size_of::<Subscriber>(), 16 + 3 * size_of::<usize>());
}
