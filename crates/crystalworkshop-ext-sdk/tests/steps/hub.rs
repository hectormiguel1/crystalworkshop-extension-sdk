//! Steps of `hub.feature`, `gateway.feature`, `progress.feature`,
//! `ui.feature` and `datalog.feature`: each runs one shared case of
//! `tests/support/*_cases.rs` (the same cases the unit tests run).
use super::{Sdk, datalog_cases, gateway_cases, hub_cases, progress_cases, ui_cases};
use cucumber::then;

/// The named cases of one suite.
type Cases = &'static [(&'static str, fn())];

/// Every shared case, by suite.
pub const SUITES: [(&str, Cases); 5] = [
    ("hub", hub_cases::CASES),
    ("gateway", gateway_cases::CASES),
    ("progress", progress_cases::CASES),
    ("ui", ui_cases::CASES),
    ("datalog", datalog_cases::CASES),
];

#[then(regex = r#"^the (hub|gateway|progress|ui|datalog) check "(\w+)" holds$"#)]
fn check(_: &mut Sdk, suite: String, case: String) {
    let (_, cases) = SUITES.iter().find(|s| s.0 == suite).expect("a suite");
    let (_, run) = cases
        .iter()
        .find(|c| c.0 == case)
        .unwrap_or_else(|| panic!("unknown {suite} case {case}"));
    run();
}
