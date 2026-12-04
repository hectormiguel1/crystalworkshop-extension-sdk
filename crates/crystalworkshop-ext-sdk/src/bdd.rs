//! Per-scenario timer and the shared runner of the Cucumber binaries
//! (`harness = false`).
//!
//! [`run_features`] wires the timer in; every scenario at or over 1000 ms prints
//! `SLOW SCENARIO <ms> ms <feature>: <scenario>`; a summary prints when the
//! binary exits. Report-only: it never fails the run.
//!
//! The core ([`Timer`]) takes the clock as an argument, so it is tested with
//! injected times and never sleeps.

/// One Cucumber step per contract fn, for steps that only call the contract:
/// `contract_steps!(World, module; then "step text" => contract_fn, ...)`
/// expands to `#[then("step text")] fn contract_fn(_: &mut World) { module::contract_fn(); }`.
/// `with w => expr` passes `expr` (which may use `w`) as the contract's argument.
#[macro_export]
macro_rules! contract_steps {
    ($world:ident, $module:path; $($kind:ident $text:literal => $name:ident),+ $(,)?) => {
        $( #[$crate::cucumber::$kind($text)] fn $name(_: &mut $world) { use $module as contracts; contracts::$name(); } )+
    };
    ($world:ident, $module:path, with $w:ident => $arg:expr; $($kind:ident $text:literal => $name:ident),+ $(,)?) => {
        $( #[$crate::cucumber::$kind($text)] fn $name($w: &mut $world) { use $module as contracts; contracts::$name($arg); } )+
    };
}

/// Size budget of a Cucumber World, in bytes.
///
/// cucumber 0.23 moves the World by value (`Option<W>`) through every
/// scenario, step and hook future. Those executor futures are monomorphised
/// in the unoptimised spec binary, where each move is its own stack slot:
/// the main thread needs about 330 bytes of stack per World byte. A World
/// that holds a `StudioApp` (about 23 KiB) inline needs about 8 MiB, and one
/// that also holds its harness overflows the default main-thread stack
/// before the first step runs.
/// Worlds box their large fields to stay within this budget (under a
/// third of the default stack); [`crate::small_world!`] enforces it at compile
/// time.
pub const MAX_WORLD_BYTES: usize = 8192;

/// Fails the build when a Cucumber World exceeds [`MAX_WORLD_BYTES`].
/// `small_world!(W, opaque)` also gives `W` a `Debug` that names only the type.
#[macro_export]
macro_rules! small_world {
    ($world:ty) => {
        const _: () = assert!(
            ::std::mem::size_of::<$world>() <= crystalworkshop_ext_sdk::MAX_WORLD_BYTES,
            "Cucumber World above ff13_scenario_timer::MAX_WORLD_BYTES: box its large fields"
        );
    };
    ($world:ty, opaque) => {
        $crate::small_world!($world);
        impl ::std::fmt::Debug for $world {
            fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
                f.debug_struct(stringify!($world)).finish_non_exhaustive()
            }
        }
    };
}

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use std::fmt::Debug;
use std::path::PathBuf;

use cucumber::World;
use cucumber::codegen::WorldInventory;
use cucumber::event::ScenarioFinished;
use cucumber::gherkin::{Feature, Rule, Scenario};
use futures::future::LocalBoxFuture;

/// Budget per scenario, in milliseconds.
pub const MAX_MS: u64 = 1000;

/// One scenario at or over the budget.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Slow {
    /// Elapsed scenario time in milliseconds.
    pub ms: u128,
    /// Name of the containing feature.
    pub feature: String,
    /// Name of the scenario.
    pub scenario: String,
}

impl Slow {
    /// Formats the timing report line for this scenario.
    pub fn line(&self) -> String {
        format!(
            "SLOW SCENARIO {} ms {}: {}",
            self.ms, self.feature, self.scenario
        )
    }
}

/// Start times of running scenarios and the slow ones seen so far.
#[derive(Debug)]
pub struct Timer {
    max_ms: u64,
    running: HashMap<String, Duration>,
    finished: usize,
    slow: Vec<Slow>,
}

impl Timer {
    /// Starts with no recorded scenarios and the given budget in milliseconds.
    pub fn new(max_ms: u64) -> Self {
        Self {
            max_ms,
            running: HashMap::new(),
            finished: 0,
            slow: Vec::new(),
        }
    }

    /// Records that `key` started at clock reading `now`.
    pub fn start(&mut self, key: &str, now: Duration) {
        self.running.insert(key.to_owned(), now);
    }

    /// Records that `key` finished at `now`. Returns the slow entry when it
    /// ran for at least the budget. A finish without a start counts as a
    /// finished scenario that took no time.
    pub fn finish(
        &mut self,
        key: &str,
        feature: &str,
        scenario: &str,
        now: Duration,
    ) -> Option<Slow> {
        self.finished += 1;
        let began = self.running.remove(key).unwrap_or(now);
        let ms = now.saturating_sub(began).as_millis();
        if ms < u128::from(self.max_ms) {
            return None;
        }
        let slow = Slow {
            ms,
            feature: feature.to_owned(),
            scenario: scenario.to_owned(),
        };
        self.slow.push(slow.clone());
        Some(slow)
    }

    /// Returns the number of finished scenarios.
    pub fn finished(&self) -> usize {
        self.finished
    }

    /// Returns the scenarios that met or exceeded the timing budget.
    pub fn slow(&self) -> &[Slow] {
        &self.slow
    }

    /// Slowest first, then the totals.
    pub fn summary(&self) -> String {
        let mut slow = self.slow.clone();
        slow.sort_by_key(|a| std::cmp::Reverse(a.ms));
        let mut out = format!(
            "SCENARIO TIMING: {} of {} scenarios at or over {} ms",
            slow.len(),
            self.finished,
            self.max_ms
        );
        for s in &slow {
            out.push('\n');
            out.push_str(&format!("  {} ms {}: {}", s.ms, s.feature, s.scenario));
        }
        out
    }
}

/// Identity of a scenario inside a run: feature, source line and name.
pub fn scenario_key(feature: &str, line: usize, scenario: &str) -> String {
    format!("{feature}:{line}:{scenario}")
}

struct Global {
    timer: Mutex<Timer>,
    epoch: Instant,
}

static GLOBAL: OnceLock<Global> = OnceLock::new();

fn global() -> &'static Global {
    GLOBAL.get_or_init(|| {
        register_exit_summary();
        Global {
            timer: Mutex::new(Timer::new(MAX_MS)),
            epoch: Instant::now(),
        }
    })
}

fn lock() -> std::sync::MutexGuard<'static, Timer> {
    global().timer.lock().unwrap_or_else(|e| e.into_inner())
}

fn now() -> Duration {
    global().epoch.elapsed()
}

fn key_of(feature: &Feature, scenario: &Scenario) -> String {
    scenario_key(&feature.name, scenario.position.line, &scenario.name)
}

/// Cucumber `before` hook: starts the scenario's clock.
pub fn before<'a, W>(
    feature: &'a Feature,
    _rule: Option<&'a Rule>,
    scenario: &'a Scenario,
    _world: &'a mut W,
) -> LocalBoxFuture<'a, ()> {
    Box::pin(async move { note_start(feature, scenario) })
}

/// Cucumber `after` hook: stops the clock and reports a slow scenario.
pub fn after<'a, W>(
    feature: &'a Feature,
    _rule: Option<&'a Rule>,
    scenario: &'a Scenario,
    _finished: &'a ScenarioFinished,
    _world: Option<&'a mut W>,
) -> LocalBoxFuture<'a, ()> {
    Box::pin(async move { note_finish(feature, scenario) })
}

/// For runners that already have their own `after` hook: call this from it.
pub fn note_start(feature: &Feature, scenario: &Scenario) {
    let t = now();
    lock().start(&key_of(feature, scenario), t);
}

/// For runners that already have their own `after` hook: call this from it.
pub fn note_finish(feature: &Feature, scenario: &Scenario) {
    let t = now();
    let slow = lock().finish(&key_of(feature, scenario), &feature.name, &scenario.name, t);
    if let Some(slow) = slow {
        println!("{}", slow.line());
    }
}

/// Runs the feature files under `dir` whose stem is in `stems`, one scenario
/// at a time with the timer, failing on skipped steps; panics when a scenario
/// fails. `CRUX_BDD_FEATURE=<stem>` runs only that file.
pub fn run_features<W>(dir: &str, stems: &'static [&'static str])
where
    W: World + WorldInventory + Debug,
{
    run_features_then::<W>(dir, stems, || {});
}

/// [`run_features`], calling `after_each` once each scenario finished.
pub fn run_features_then<W>(dir: &str, stems: &'static [&'static str], after_each: fn())
where
    W: World + WorldInventory + Debug,
{
    let only = std::env::var("CRUX_BDD_FEATURE").ok();
    futures::executor::block_on(
        W::cucumber()
            .max_concurrent_scenarios(1)
            .fail_on_skipped()
            .before(before)
            .after(move |feature, _, scenario, _, _| {
                Box::pin(async move {
                    note_finish(feature, scenario);
                    after_each();
                })
            })
            .filter_run_and_exit(PathBuf::from(dir), move |feature, _, _| {
                let stem = feature
                    .path
                    .as_ref()
                    .and_then(|p| p.file_stem())
                    .and_then(|s| s.to_str())
                    .unwrap_or("");
                stems.contains(&stem) && only.as_deref().is_none_or(|o| o == stem)
            }),
    );
}

/// Prints the summary. Runs from the exit handler.
fn report_at_exit() {
    println!("{}", lock().summary());
}

unsafe extern "C" {
    fn atexit(callback: extern "C" fn()) -> i32;
}

extern "C" fn at_exit_cb() {
    report_at_exit();
}

fn register_exit_summary() {
    // SAFETY: `atexit` is the C runtime's registration call; the callback is
    // a plain `extern "C" fn` that only prints.
    unsafe {
        atexit(at_exit_cb);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn only_scenarios_at_the_budget_are_slow() {
        let mut t = Timer::new(1000);
        t.start("a", ms(0));
        t.start("b", ms(0));
        t.start("c", ms(0));
        assert_eq!(t.finish("a", "F", "fast", ms(999)), None);
        let slow = t.finish("b", "F", "edge", ms(1000)).unwrap();
        assert_eq!(slow.line(), "SLOW SCENARIO 1000 ms F: edge");
        assert!(t.finish("c", "G", "slow", ms(2500)).is_some());
        assert_eq!(t.finished(), 3);
        assert_eq!(t.slow().len(), 2);
    }

    #[test]
    fn finish_without_start_is_not_slow() {
        let mut t = Timer::new(1);
        assert_eq!(t.finish("ghost", "F", "s", ms(50_000)), None);
        assert_eq!(t.finished(), 1);
    }

    #[test]
    fn summary_lists_slowest_first_without_the_per_scenario_prefix() {
        let mut t = Timer::new(100);
        for (k, end) in [("a", 150), ("b", 900), ("c", 10)] {
            t.start(k, ms(0));
            t.finish(k, "F", k, ms(end));
        }
        let s = t.summary();
        let lines: Vec<_> = s.lines().collect();
        assert_eq!(
            lines[0],
            "SCENARIO TIMING: 2 of 3 scenarios at or over 100 ms"
        );
        assert_eq!(lines[1], "  900 ms F: b");
        assert_eq!(lines[2], "  150 ms F: a");
        assert!(!s.contains("SLOW SCENARIO"));
    }

    #[test]
    fn keys_separate_outline_rows() {
        assert_ne!(scenario_key("F", 3, "s"), scenario_key("F", 4, "s"));
    }

    #[test]
    fn hooks_time_a_parsed_scenario() {
        use cucumber::gherkin::GherkinEnv;
        let text = "Feature: Timing\n  Scenario: quick\n    Given a thing\n";
        let feature = Feature::parse(text, GherkinEnv::default()).unwrap();
        let scenario = &feature.scenarios[0];
        let mut world = ();
        futures::executor::block_on(before(&feature, None, scenario, &mut world));
        let done = ScenarioFinished::StepPassed;
        futures::executor::block_on(after(&feature, None, scenario, &done, Some(&mut world)));
        assert!(lock().finished() >= 1);
        report_at_exit();
    }
}
