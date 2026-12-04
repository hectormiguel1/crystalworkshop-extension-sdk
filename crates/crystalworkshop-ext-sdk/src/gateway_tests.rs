//! Unit tests: every shared case of `tests/support/gateway_cases.rs`, plus
//! the checks that need the 32-bit Windows process.
#[allow(dead_code)]
mod cases {
    include!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/support/gateway_cases.rs"
    ));
}

macro_rules! cases {
    ($($(#[$m:meta])* $name:ident),* $(,)?) => {$(
        $(#[$m])*
        #[test]
        fn $name() {
            cases::$name();
        }
    )*};
}

cases!(
    channels_are_four_printable_characters,
    the_point_is_verified_for_xiii_only,
    an_unknown_channel_is_retail_and_a_registered_one_answers,
    open_installs_once_and_a_second_unit_chains,
    a_failed_open_leaves_nothing,
    #[cfg(not(all(windows, target_arch = "x86")))]
    open_off_the_game_has_no_detour,
);

#[test]
fn every_case_is_listed_once() {
    let mut names: Vec<&str> = cases::CASES.iter().map(|c| c.0).collect();
    let n = names.len();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), n);
}

#[cfg(all(windows, target_arch = "x86"))]
use cases::*;
#[cfg(all(windows, target_arch = "x86"))]
use crystalworkshop_ext_sdk::{abi::GAME_XIII, gateway::*, hub::Unit, testing::FakeMemory};

/// The retail entry under the detour: echoes the op plus its arguments.
#[cfg(all(windows, target_arch = "x86"))]
extern "C" fn original(op: u32, version: u32, query: u32, a: u32, b: u32, _: usize) -> u32 {
    op + version + query + a + b
}

#[cfg(all(windows, target_arch = "x86"))]
#[test]
fn the_native_detour_answers_channels_and_calls_the_original() {
    type Entry = extern "C" fn(u32, u32, u32, u32, u32, usize) -> u32;
    let live = Unit::live(GAME_XIII).unwrap();
    let claim = live
        .claim(
            &XIII,
            crystalworkshop_ext_sdk::image::Image {
                base: BASE,
                size: 0x100_0000,
            },
            &retail(),
            &FakeMemory::default(),
        )
        .unwrap();
    claim.commit(detour(), original as Entry as usize).unwrap();
    register(&live, *b"CRUC", crucible).unwrap();
    // SAFETY: the SDK's cdecl detour.
    let entry: Entry = unsafe { core::mem::transmute(detour()) };
    assert_eq!(entry(channel(*b"CRUC"), 1, 1, 2, 3, 0), 5);
    assert_eq!(
        entry(4, 1, 2, 3, 4, 0),
        14,
        "a retail op reaches the original"
    );
    assert_eq!(
        entry(channel(*b"NONE"), 0, 0, 0, 0, 0),
        channel(*b"NONE"),
        "so does an unknown channel"
    );
    live.release();
    assert_eq!(entry(4, 1, 2, 3, 4, 0), 0, "released: no trampoline");
}
