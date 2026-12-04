//! Unit tests: every shared case of `tests/support/hub_cases.rs`, plus
//! the checks that need the 32-bit Windows process.
#[allow(dead_code)]
mod cases {
    include!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/support/hub_cases.rs"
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
    the_first_unit_installs_and_a_second_one_chains,
    nobody_answers_and_the_original_runs,
    exclusive_keys_and_capacity,
    every_point_record_can_be_taken,
    unload_order_keeps_the_survivor_working,
    a_stale_owner_is_replaced,
    foreign_bytes_and_another_layout_fail_closed,
    a_unit_that_cannot_be_pinned_installs_nothing,
    #[cfg(not(all(windows, target_arch = "x86")))]
    the_live_table_is_one_per_thread_off_the_game,
    points_have_names_and_errors_read_well,
    the_layout_is_fixed,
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
use cases::pin;
#[cfg(all(windows, target_arch = "x86"))]
use crystalworkshop_ext_sdk::hub::{Hub, Unit};

#[cfg(all(windows, target_arch = "x86"))]
#[test]
fn the_live_table_is_the_process_section() {
    let a = Unit::live(1).unwrap();
    let b = std::thread::spawn(|| Unit::live(1).unwrap().table() as *const Hub as usize)
        .join()
        .unwrap();
    assert_eq!(
        a.table() as *const Hub as usize,
        b,
        "one section per process"
    );
    assert_eq!(
        a.module(),
        crystalworkshop_ext_sdk::win::module_base(pin as fn() -> bool as usize)
    );
    assert!(Unit::live(4).is_err());
}

#[test]
fn a_racing_first_mapping_is_published_once_and_the_loser_is_released() {
    use core::sync::atomic::{AtomicPtr, Ordering};
    let (mut a, mut b) = (1u8, 2u8);
    let slot = AtomicPtr::new(core::ptr::null_mut());
    let mut released = Vec::new();
    let first = super::publish_once(&slot, &mut a, |p| released.push(p));
    assert_eq!(first, &mut a as *mut u8);
    assert!(released.is_empty());
    // A second mapper that lost the race gets the winner's view back and
    // releases its own.
    let second = super::publish_once(&slot, &mut b, |p| released.push(p));
    assert_eq!(second, &mut a as *mut u8);
    assert_eq!(released, [&mut b as *mut u8]);
    assert_eq!(slot.load(Ordering::Acquire), &mut a as *mut u8);
}
