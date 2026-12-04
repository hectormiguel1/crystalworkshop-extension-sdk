//! Unit tests: every shared case of `tests/support/progress_cases.rs`, plus
//! the checks that need the 32-bit Windows process.
#[allow(dead_code)]
mod cases {
    include!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/support/progress_cases.rs"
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
    the_clear_save_is_the_last_save_point_at_the_rolled_back_scenario,
    a_plain_clear_save_latches_finished_for_its_slot,
    a_later_save_elsewhere_stays_finished_and_a_new_game_clears_it,
    an_old_clear_save_without_a_record_latches_on_load,
    the_latch_and_the_record,
    an_unknown_event_reaches_the_store_unchanged,
    the_getters_are_verified_for_xiii,
);

#[test]
fn every_case_is_listed_once() {
    let mut names: Vec<&str> = cases::CASES.iter().map(|c| c.0).collect();
    let n = names.len();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), n);
}
