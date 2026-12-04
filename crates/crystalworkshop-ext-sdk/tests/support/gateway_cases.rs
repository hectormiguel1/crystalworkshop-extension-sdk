// Shared gateway cases: the unit tests (`src/gateway_tests.rs`, through
// `include!`) and the Cucumber steps (`tests/steps/hub.rs`) run each one.
use core::sync::atomic::{AtomicUsize, Ordering};
use crystalworkshop_ext_sdk::abi::{GAME_LR, GAME_XIII, GAME_XIII_2};
use crystalworkshop_ext_sdk::gateway::*;
use crystalworkshop_ext_sdk::host::Host;
use crystalworkshop_ext_sdk::hub::{Hub, HubError, Role, Unit, points};
use crystalworkshop_ext_sdk::testing::{FakeHost, FakeImage, FakeMemory};
use crystalworkshop_ext_sdk::unit::{Init, run_init};
use std::cell::Cell;

pub const CASES: &[(&str, fn())] = &[
    (
        "channels_are_four_printable_characters",
        channels_are_four_printable_characters,
    ),
    (
        "the_point_is_verified_for_xiii_only",
        the_point_is_verified_for_xiii_only,
    ),
    (
        "an_unknown_channel_is_retail_and_a_registered_one_answers",
        an_unknown_channel_is_retail_and_a_registered_one_answers,
    ),
    (
        "open_installs_once_and_a_second_unit_chains",
        open_installs_once_and_a_second_unit_chains,
    ),
    ("a_failed_open_leaves_nothing", a_failed_open_leaves_nothing),
    (
        "the_live_detour_matches_target",
        the_live_detour_matches_target,
    ),
];

pub const BASE: usize = 0x40_0000;
pub const A: usize = 0x1000_0000;
pub const B: usize = 0x2000_0000;
pub const DETOUR: usize = 0x1000_1000;

pub fn pin() -> bool {
    true
}

pub fn units() -> (Unit, Unit) {
    let t: &'static Hub = Box::leak(Box::new(Hub::new()));
    (
        Unit::new(t, A, GAME_XIII, pin),
        Unit::new(t, B, GAME_XIII, pin),
    )
}

pub fn retail() -> FakeImage {
    FakeImage::with(&[core::slice::from_ref(&XIII.site)])
}

pub fn hooked(code: &FakeImage, detour: usize) {
    let at = BASE + XIII.site.rva as usize;
    let rel = (detour as u32).wrapping_sub(at as u32 + 5);
    let mut jmp = [0xe9, 0, 0, 0, 0];
    jmp[1..].copy_from_slice(&rel.to_le_bytes());
    code.put(XIII.site.rva, &jmp);
}

pub fn crucible(call: &Call) -> i32 {
    match call.query {
        0 => channel(*b"CRU1") as i32,
        1 => (call.a + call.b) as i32,
        _ => -1,
    }
}
pub fn tuning(_: &Call) -> i32 {
    7
}
pub fn panics(_: &Call) -> i32 {
    panic!("handler bug")
}

pub fn ask(unit: &Unit, name: [u8; 4], query: u32) -> Option<i32> {
    answer(unit, &Call::new(channel(name), 1, query, 2, 3, 0))
}

/// Run `f` in an init scope over `host`; returns its result.
pub fn in_init<R>(host: &FakeHost, f: impl FnOnce(&Init) -> R) -> R {
    let out = Cell::new(None);
    // SAFETY: a complete fake context.
    unsafe {
        run_init(host.context(), |init| {
            out.set(Some(f(init)));
            Ok(())
        })
    };
    out.take().unwrap()
}

pub fn channels_are_four_printable_characters() {
    assert_eq!(channel(*b"CRUC"), 0x4352_5543);
    assert_eq!(channel(*b"TUNE"), 0x5455_4e45);
    assert!(valid_channel(channel(*b"CRUC")));
    assert!(valid_channel(channel(*b"a~!0")));
    for bad in [
        0,
        1,
        9,
        channel(*b"CR C"),
        channel(*b"CRU\0"),
        channel(*b"\x7fCRU"),
    ] {
        assert!(!valid_channel(bad), "{bad:#x}");
    }
    let call = Call::new(1, 2, 3, 4, 5, 6);
    assert_eq!(call.size as usize, size_of::<Call>());
    assert_eq!(
        (
            call.channel,
            call.version,
            call.query,
            call.a,
            call.b,
            call.string
        ),
        (1, 2, 3, 4, 5, 6)
    );
}

pub fn the_point_is_verified_for_xiii_only() {
    let p = point(GAME_XIII).unwrap();
    assert_eq!(p.id, points::GATEWAY);
    assert_eq!(p.site.rva, 0x0072_5b60);
    assert_eq!(p.site.kind, crystalworkshop_ext_sdk::sites::SiteKind::Hook);
    assert_eq!(&p.site.bytes[..3], [0x55, 0x8b, 0xec]);
    assert!(point(GAME_XIII_2).is_none(), "named slot: not yet located");
    assert!(point(GAME_LR).is_none(), "named slot: not yet located");
    assert!(point(99).is_none());
}

pub fn an_unknown_channel_is_retail_and_a_registered_one_answers() {
    let (a, b) = units();
    let code = retail();
    a.claim(
        &XIII,
        crystalworkshop_ext_sdk::image::Image {
            base: BASE,
            size: 0x100_0000,
        },
        &code,
        &FakeMemory::default(),
    )
    .unwrap()
    .commit(DETOUR, 0xaaaa)
    .unwrap();
    assert_eq!(ask(&a, *b"CRUC", 0), None, "nobody registered: retail");
    register(&a, *b"TUNE", tuning).unwrap();
    register(&b, *b"CRUC", crucible).unwrap();
    assert_eq!(ask(&a, *b"CRUC", 0), Some(channel(*b"CRU1") as i32));
    assert_eq!(ask(&b, *b"CRUC", 1), Some(5));
    assert_eq!(ask(&b, *b"TUNE", 0), Some(7));
    assert_eq!(ask(&b, *b"NONE", 0), None);
    assert_eq!(
        answer(&a, &Call::new(4, 1, 0, 0, 0, 0)),
        None,
        "retail ops never reach a channel"
    );
    assert_eq!(
        register(&b, *b"TUNE", crucible),
        Err(HubError::Taken {
            point: points::GATEWAY,
            key: channel(*b"TUNE")
        })
    );
    assert_eq!(
        register(&b, *b"no\0\0", crucible),
        Err(HubError::Key(channel(*b"no\0\0")))
    );
    assert!(unregister(&a, *b"TUNE"));
    assert!(!unregister(&a, *b"TUNE"));
    assert_eq!(ask(&b, *b"TUNE", 0), None);
    // A panicking handler is caught: the call goes to the retail code.
    register(&b, *b"BUGS", panics).unwrap();
    assert_eq!(ask(&a, *b"BUGS", 0), None);
    // A null record is not read either.
    // SAFETY: the dispatch checks the pointer.
    let null = unsafe { a.offer(points::GATEWAY, channel(*b"CRUC"), core::ptr::null()) };
    assert_eq!(null, None);
    // A short record (another SDK's) is not read.
    let mut short = Call::new(channel(*b"CRUC"), 1, 0, 0, 0, 0);
    short.size = 8;
    assert_eq!(answer(&a, &short), None);
}

pub fn open_installs_once_and_a_second_unit_chains() {
    static FIRST: AtomicUsize = AtomicUsize::new(0);
    static SECOND: AtomicUsize = AtomicUsize::new(0);
    let fake = FakeHost::new(GAME_XIII);
    let (a, b) = units();
    let code = retail();
    let role = in_init(&fake, |init| {
        open_with(
            init,
            &a,
            &code,
            &FakeMemory::default(),
            DETOUR,
            &FIRST,
            &[(*b"CRUC", crucible)],
        )
    });
    assert_eq!(role, Ok(Role::Install));
    let hooks = FakeHost::hooks();
    assert_eq!(hooks.len(), 1);
    assert_eq!(
        (hooks[0].target, hooks[0].detour),
        (BASE + 0x0072_5b60, DETOUR)
    );
    assert!(hooks[0].enabled);
    assert_eq!(a.trampoline(points::GATEWAY), FIRST.load(Ordering::Acquire));
    assert!(FakeHost::logged(
        "gateway: Party_CallNative @ 0x00b25b60 hooked; channels 'CRUC'"
    ));
    hooked(&code, DETOUR);
    let role = in_init(&fake, |init| {
        open_with(
            init,
            &b,
            &code,
            &FakeMemory::default(),
            0x2000_1000,
            &SECOND,
            &[(*b"TUNE", tuning)],
        )
    });
    assert_eq!(role, Ok(Role::Chained));
    assert_eq!(FakeHost::hooks().len(), 1, "no second hook");
    assert_eq!(SECOND.load(Ordering::Acquire), 0);
    assert!(FakeHost::logged(
        "chained to the unit at 0x10000000; channels 'TUNE'"
    ));
    assert_eq!(ask(&b, *b"CRUC", 1), Some(5));
    assert_eq!(ask(&a, *b"TUNE", 1), Some(7));
    // Shutdown: the subscriber leaves, then the owner removes its hook.
    let host = unsafe { Host::from_raw(fake.context()) }.unwrap();
    close(&host, &b);
    assert_eq!(FakeHost::hooks().len(), 1);
    assert_eq!(ask(&a, *b"TUNE", 1), None);
    close(&host, &a);
    assert!(FakeHost::hooks().is_empty());
    assert_eq!(a.trampoline(points::GATEWAY), 0);
    assert_eq!(FIRST.load(Ordering::Acquire), 0);
}

pub fn a_failed_open_leaves_nothing() {
    static SLOT: AtomicUsize = AtomicUsize::new(0);
    let image_code = retail();
    // The hook cannot be created.
    let fake = FakeHost::new(GAME_XIII);
    let (a, b) = units();
    FakeHost::fail_hook_create_at(0);
    let r = in_init(&fake, |init| {
        open_with(
            init,
            &a,
            &image_code,
            &FakeMemory::default(),
            DETOUR,
            &SLOT,
            &[(*b"CRUC", crucible)],
        )
    });
    assert!(matches!(r, Err(HubError::Hook(_))), "{r:?}");
    assert_eq!(a.record(points::GATEWAY), Ok(None));
    assert!(FakeHost::logged("gateway: not installed"));
    // A channel another unit holds: the new owner's hook comes off again.
    let fake = FakeHost::new(GAME_XIII);
    let r = in_init(&fake, |init| {
        open_with(
            init,
            &a,
            &image_code,
            &FakeMemory::default(),
            DETOUR,
            &SLOT,
            &[(*b"CRUC", crucible), (*b"CRUC", tuning)],
        )
    });
    assert_eq!(
        r,
        Err(HubError::Taken {
            point: points::GATEWAY,
            key: channel(*b"CRUC")
        })
    );
    assert!(FakeHost::hooks().is_empty());
    assert_eq!(a.record(points::GATEWAY).unwrap().map(|r| r.owner), Some(0));
    assert_eq!(ask(&b, *b"CRUC", 0), None);
    // Another build, another game, no detour.
    let fake = FakeHost::new(GAME_XIII);
    let other = FakeImage::new();
    let r = in_init(&fake, |init| {
        open_with(init, &a, &other, &FakeMemory::default(), DETOUR, &SLOT, &[])
    });
    assert!(matches!(r, Err(HubError::Site { .. })));
    let fake = FakeHost::new(GAME_XIII_2);
    let r = in_init(&fake, |init| {
        open_with(
            init,
            &a,
            &image_code,
            &FakeMemory::default(),
            DETOUR,
            &SLOT,
            &[],
        )
    });
    assert_eq!(
        r,
        Err(HubError::Unsupported {
            point: points::GATEWAY,
            game: GAME_XIII_2
        })
    );
    let fake = FakeHost::new(GAME_XIII);
    let r = in_init(&fake, |init| {
        open_with(init, &a, &image_code, &FakeMemory::default(), 0, &SLOT, &[])
    });
    assert_eq!(
        r,
        Err(HubError::Unsupported {
            point: points::GATEWAY,
            game: GAME_XIII
        })
    );
}

pub fn the_live_detour_matches_target() {
    #[cfg(not(all(windows, target_arch = "x86")))]
    {
        // The native detour exists only in the 32-bit Windows DLL.
        assert_eq!(detour(), 0);
        let fake = FakeHost::new(GAME_XIII);
        let r = in_init(&fake, |init| {
            open(init, &retail(), &FakeMemory::default(), &[])
        });
        assert!(matches!(r, Err(HubError::Unsupported { .. })), "{r:?}");
    }
    #[cfg(all(windows, target_arch = "x86"))]
    {
        assert_ne!(detour(), 0);
    }
}
