//! # crystalworkshop-ext-sdk
//!
//! The SDK for **Crux extension units**: native DLL mods for the
//! FINAL FANTASY XIII trilogy (32-bit Windows; Wine/Proton) that the
//! Crux host loads from a mod's container and initializes with its
//! service context.
//!
//! A unit is an ordinary `cdylib` that exports exactly `init` and
//! `shutdown`. This crate gives it:
//!
//! * [`abi`] — the host ABI, defined once (`#[repr(C)]` mirrors of the C
//!   headers, checked against them by this crate's tests);
//! * [`host`] — a validated [`host::Host`]: logging, merged-container file
//!   reads, version/size-guarded service tables;
//! * [`unit`](mod@unit) — [`ff13_unit!`] for the two exports, the init scope
//!   ([`unit::Init`]) and the host's return codes; panics never cross the
//!   boundary; [`lifecycle!`] declares the unit's host slot, `log` and
//!   `on_save`;
//! * [`sites`](mod@sites) — [`sites!`] tables of byte-verified game addresses with one
//!   shared policy for retail bytes and other mods' detours, verified with
//!   the unit's log lines ([`sites::verify_logged`]);
//! * [`image`] — the loaded image, [`image::Code`] reads and writes by RVA
//!   and the [`image::Ledger`] of patches written all or nothing and
//!   restored at shutdown;
//! * [`hooks`] — create/enable/disable/remove through the host's MinHook,
//!   all-or-nothing installs with rollback;
//! * [`storage`] — host-owned persistent regions (`mod-state.dat`; never
//!   the game's saves) and [`packed`] records for them, with
//!   `#[derive(PackedRecord)]`;
//! * [`settings`](mod@settings) — [`settings!`] providers for the shared Mod Settings menu;
//! * [`save_events`] — save/load/new-game notifications;
//! * [`derived`] and [`manifest`] — `#[derive(Settings)]`: one struct tree
//!   for a unit's stored settings, its in-game rows and the settings
//!   manifest a mod manager reads from the DLL;
//! * [`param`] — lock-free settings values for hook paths;
//! * [`per_save`] — settings and state kept per save slot (host storage
//!   keyed by the save events' profile and slot; never the game's saves);
//! * [`texts`] — a unit's own menu texts (ZTR keys, catalog checks);
//! * [`menu`] — new entries in the main (pause) menu of all three games,
//!   shared between every unit in the process; choosing one never writes
//!   the game's saves;
//! * [`shared`] — one named shared section per process, with its lock and
//!   version/size guard, for tables every unit sees;
//! * [`hub`] — shared hook points: the first unit hooks a game function,
//!   later units register behind it (registration order, first answer
//!   wins, else the game's code);
//! * [`gateway`] — the script → unit gateway: a unit answers
//!   `Party.callPartyNative` calls on its four-character channel;
//! * [`ui`] — window skins, banner skins, banners from native code and
//!   served texts, shared between every unit in the process;
//! * [`datalog`] — mod entries in FINAL FANTASY XIII's Datalog (category
//!   rows, NEW badges, the "Datalog updated" notice, pages unlocked one at
//!   a time), shared between every unit in the process; the state follows
//!   the save slot in host storage, never the save;
//! * [`progress`] — the scenario flag, the save point and "the game is
//!   finished", latched per save slot;
//! * [`log`] — allocation-free stack lines for hook paths and the unit's
//!   log [`log::Tag`];
//! * [`pe`] — export-table checks for built units;
//! * [`testing`] — an in-memory host, a fake image, a fake game for
//!   menu entries, fake GUI resources and a fake Datalog, for unit tests.
//!
//! ```no_run
//! use crystalworkshop_ext_sdk::{abi, host::{Requirements, Service}, unit::{Init, InitError, InitResult}};
//!
//! const NEEDS: Requirements = Requirements {
//!     game: Some(abi::GAME_XIII),
//!     services: &[Service::Log],
//!     image: true,
//! };
//!
//! fn start(init: &Init) -> InitResult {
//!     let host = init.host();
//!     host.require(&NEEDS).map_err(|why| {
//!         host.error(format_args!("hello: {why}"));
//!         InitError::UNUSABLE_CONTEXT
//!     })?;
//!     host.info(format_args!("hello: running on game {}", host.game()));
//!     Ok(())
//! }
//!
//! crystalworkshop_ext_sdk::ff13_unit! { init: start }
//! ```
//!
//! Build the shipping DLL for `i686-pc-windows-gnu` with a profile that
//! keeps `panic = "unwind"` (the boundary catches panics) and verify its
//! exports with the `export_check` example. See the crate README and
//! `examples/hello-unit` for a complete unit with settings, storage and a
//! verified call site.
#![warn(missing_docs)]

// Lets `#[derive(PackedRecord)]` expand inside this crate's own tests.
extern crate self as crystalworkshop_ext_sdk;

pub mod abi;
pub mod datalog;
pub mod derived;
pub mod gateway;
pub mod hooks;
pub mod host;
pub mod hub;
pub mod image;
pub mod log;
pub mod manifest;
pub mod menu;
pub mod packed;
pub mod param;
pub mod pe;
pub mod per_save;
pub mod progress;
pub mod save_events;
pub mod settings;
pub mod shared;
pub mod sites;
pub mod storage;
pub mod testing;
pub mod texts;
pub mod ui;
pub mod unit;

/// Windows-only helpers (live process memory, code writes, pinning).
#[cfg(windows)]
pub mod win;

#[cfg(test)]
mod header;

#[cfg(all(test, feature = "derive"))]
#[path = "derived_derive_tests.rs"]
mod derived_derive_tests;

#[cfg(all(test, feature = "derive"))]
#[path = "derived_global_derive_tests.rs"]
mod derived_global_derive_tests;

/// `#[derive(PackedRecord)]`: see [`packed::PackedRecord`].
#[cfg(feature = "derive")]
pub use crystalworkshop_ext_sdk_derive::PackedRecord;

/// `#[derive(Settings)]`: a settings tree (see [`derived`]).
///
/// ```
/// use std::borrow::Cow;
/// use crystalworkshop_ext_sdk::{Settings, abi, derived::Status};
///
/// fn status() -> Cow<'static, str> {
///     Cow::Borrowed("ok")
/// }
///
/// #[derive(Settings)]
/// #[settings(id = "hello", unit = "example.hello", game = abi::GAME_XIII,
///     record(params = PARAMS, store = STORE, version = 1))]
/// pub struct Hello {
///     #[setting(status = status, label = "Status")]
///     pub state: Status,
///     #[setting(label = "General", help = "Kept with each save slot.")]
///     pub general: General,
/// }
///
/// #[derive(Settings)]
/// pub struct General {
///     #[packed(flag)]
///     #[setting(label = "Enabled")]
///     pub enabled: bool,
///     #[packed(default = 3, min = 1, max = 9, at = 0)]
///     #[setting(label = "Level", help = "1 to 9.", step = 1)]
///     pub level: u32,
/// }
///
/// fn main() {
///     use crystalworkshop_ext_sdk::per_save::Adapter;
///     assert_eq!(LEVEL.get(), 3);
///     assert_eq!(PARAMS.fields()[0].key, "Level");
///     assert_eq!(STORE.region_id().unwrap(), "example.hello.per_save");
///     assert!(Hello::MANIFEST.starts_with(b"CWSET"));
///     assert_eq!(PARAMS.layout_hash(), crystalworkshop_ext_sdk::per_save::layout_hash(1, PARAMS.fields()));
/// }
/// ```
///
/// A stored key used twice in one tree does not compile:
///
/// ```compile_fail,E0080
/// use crystalworkshop_ext_sdk::{Settings, abi};
///
/// #[derive(Settings)]
/// #[settings(id = "dup", unit = "example.dup", game = abi::GAME_XIII,
///     record(params = PARAMS, store = STORE, version = 1))]
/// pub struct Dup {
///     #[setting(label = "A")]
///     pub a: A,
///     #[setting(label = "B")]
///     pub b: B,
/// }
///
/// #[derive(Settings)]
/// pub struct A {
///     #[packed(flag, key = "Same")]
///     #[setting(label = "On")]
///     pub on: bool,
/// }
///
/// #[derive(Settings)]
/// pub struct B {
///     #[packed(key = "same", max = 3, at = 0)]
///     #[setting(label = "N")]
///     pub n: u8,
/// }
///
/// fn main() {}
/// ```
///
/// A global record (one host region for every save; the unit's own store
/// reads and writes it) takes `global`, `region` and `schema`, no `store`
/// and no flag field. A negative bound names a const:
///
/// ```
/// use crystalworkshop_ext_sdk::{Settings, abi};
///
/// const REGION: &str = "example.camera";
/// const MIN_OFFSET: i32 = -30;
///
/// #[derive(Settings)]
/// #[settings(id = "camera", unit = "example.camera", game = abi::GAME_XIII,
///     record(global, params = PARAMS, version = 1, region = REGION, schema = 2))]
/// pub struct Camera {
///     #[setting(label = "Field camera")]
///     pub field: FieldCamera,
/// }
///
/// #[derive(Settings)]
/// pub struct FieldCamera {
///     #[packed(default = 0, min = MIN_OFFSET, max = 60, at = 0)]
///     #[setting(label = "Field of view offset", suffix = " deg")]
///     pub offset: i32,
/// }
///
/// fn main() {
///     assert_eq!((OFFSET.default, OFFSET.min, OFFSET.max), (30, 0, 90));
///     assert_eq!(PARAMS.region(), "example.camera");
///     assert_eq!(PARAMS.values(), vec![0]);
///     assert_eq!(PARAMS.fields()[0].min, -30);
///     assert!(Camera::MANIFEST.starts_with(b"CWSET"));
/// }
/// ```
///
/// Per-save and global records in one tree do not compile
/// (`derived::error::MIXED`):
///
/// ```compile_fail,E0080
/// use crystalworkshop_ext_sdk::{Settings, abi};
///
/// #[derive(Settings)]
/// #[settings(id = "mixed", unit = "example.mixed", game = abi::GAME_XIII,
///     record(params = PARAMS, store = STORE, version = 1),
///     record(global, params = GLOBAL, version = 1, region = "example.mixed", schema = 1))]
/// pub struct Mixed {
///     #[packed(flag)]
///     #[setting(label = "On")]
///     pub on: bool,
///     #[packed(max = 3, at = 0, record = 1)]
///     #[setting(label = "N")]
///     pub n: u8,
/// }
///
/// fn main() {}
/// ```
///
/// A global record with schema 0 (or an invalid region id) does not compile
/// (`derived::error::GLOBAL`):
///
/// ```compile_fail,E0080
/// use crystalworkshop_ext_sdk::{Settings, abi};
///
/// #[derive(Settings)]
/// #[settings(id = "schema", unit = "example.schema", game = abi::GAME_XIII,
///     record(global, params = PARAMS, version = 1, region = "example.schema", schema = 0))]
/// pub struct Schema {
///     #[packed(max = 3, at = 0)]
///     #[setting(label = "N")]
///     pub n: u8,
/// }
///
/// fn main() {}
/// ```
///
/// A flag field in a global record does not compile
/// (`derived::error::GLOBAL_FLAG`):
///
/// ```compile_fail,E0080
/// use crystalworkshop_ext_sdk::{Settings, abi};
///
/// #[derive(Settings)]
/// #[settings(id = "flag", unit = "example.flag", game = abi::GAME_XIII,
///     record(global, params = PARAMS, version = 1, region = "example.flag", schema = 1))]
/// pub struct Flag {
///     #[packed(flag)]
///     #[setting(label = "On")]
///     pub on: bool,
/// }
///
/// fn main() {}
/// ```
///
/// A negative bound in a per-save record does not compile
/// (`derived::error::RANGE`):
///
/// ```compile_fail,E0080
/// use crystalworkshop_ext_sdk::{Settings, abi};
///
/// const MIN: i32 = -1;
///
/// #[derive(Settings)]
/// #[settings(id = "range", unit = "example.range", game = abi::GAME_XIII,
///     record(params = PARAMS, store = STORE, version = 1))]
/// pub struct Range {
///     #[packed(flag)]
///     #[setting(label = "On")]
///     pub on: bool,
///     #[packed(min = MIN, max = 3, at = 0)]
///     #[setting(label = "N")]
///     pub n: i32,
/// }
///
/// fn main() {}
/// ```
///
/// Rows nested deeper than `manifest::MAX_DEPTH` (8) levels do not compile
/// (`derived::error::DEPTH`): a top-level row is level 1, so at most 7
/// nested groups hold rows. Here `n` sits under 8 groups, at level 9:
///
/// ```compile_fail,E0080
/// use crystalworkshop_ext_sdk::{Settings, abi};
///
/// #[derive(Settings)]
/// #[settings(id = "deep", unit = "example.deep", game = abi::GAME_XIII,
///     record(params = PARAMS, store = STORE, version = 1))]
/// pub struct Deep {
///     #[packed(flag)]
///     #[setting(label = "On")]
///     pub on: bool,
///     #[setting(label = "L1")]
///     pub l1: L1,
/// }
///
/// #[derive(Settings)]
/// pub struct L1 {
///     #[setting(label = "L2")]
///     pub l2: L2,
/// }
///
/// #[derive(Settings)]
/// pub struct L2 {
///     #[setting(label = "L3")]
///     pub l3: L3,
/// }
///
/// #[derive(Settings)]
/// pub struct L3 {
///     #[setting(label = "L4")]
///     pub l4: L4,
/// }
///
/// #[derive(Settings)]
/// pub struct L4 {
///     #[setting(label = "L5")]
///     pub l5: L5,
/// }
///
/// #[derive(Settings)]
/// pub struct L5 {
///     #[setting(label = "L6")]
///     pub l6: L6,
/// }
///
/// #[derive(Settings)]
/// pub struct L6 {
///     #[setting(label = "L7")]
///     pub l7: L7,
/// }
///
/// #[derive(Settings)]
/// pub struct L7 {
///     #[setting(label = "L8")]
///     pub l8: L8,
/// }
///
/// #[derive(Settings)]
/// pub struct L8 {
///     #[packed(max = 3, at = 0)]
///     #[setting(label = "N")]
///     pub n: u8,
/// }
///
/// fn main() {}
/// ```
///
/// A row whose in-game state is code (hidden, shown dimmed or enabled)
/// names a `fn() -> u32` returning `abi::SETTING_VISIBLE` /
/// `abi::SETTING_ENABLED` bits (0 hides the row); the manifest marks the
/// row gated, so a mod manager keeps it editable with a note:
///
/// ```
/// use crystalworkshop_ext_sdk::{Settings, abi};
///
/// fn mode_two() -> u32 {
///     if MODE.get() == 2 {
///         abi::SETTING_VISIBLE | abi::SETTING_ENABLED
///     } else {
///         0
///     }
/// }
///
/// #[derive(Settings)]
/// #[settings(id = "gate", unit = "example.gate", game = abi::GAME_XIII,
///     record(params = PARAMS, store = STORE, version = 1))]
/// pub struct Gate {
///     #[setting(label = "General")]
///     pub general: General,
/// }
///
/// #[derive(Settings)]
/// pub struct General {
///     #[packed(flag)]
///     #[setting(label = "On")]
///     pub on: bool,
///     #[packed(max = 2, at = 0)]
///     #[setting(label = "Mode")]
///     pub mode: u32,
///     #[packed(max = 9, at = 1)]
///     #[setting(label = "Level", state = mode_two)]
///     pub level: u32,
/// }
///
/// fn main() {
///     use crystalworkshop_ext_sdk::manifest::{self, FLAG_GATED};
///     let m = &manifest::parse_all(Gate::MANIFEST).unwrap()[0];
///     let level = m.nodes.iter().find(|n| n.field == "level").unwrap();
///     assert_eq!(level.flags & FLAG_GATED, FLAG_GATED);
///     assert_eq!(mode_two(), 0);
/// }
/// ```
///
/// `state` and `enabled_when` on one row do not compile:
///
/// ```compile_fail
/// use crystalworkshop_ext_sdk::{Settings, abi};
///
/// fn gate() -> u32 {
///     abi::SETTING_VISIBLE
/// }
/// fn always() -> bool {
///     true
/// }
///
/// #[derive(Settings)]
/// #[settings(id = "both", unit = "example.both", game = abi::GAME_XIII,
///     record(params = PARAMS, store = STORE, version = 1))]
/// pub struct Both {
///     #[packed(flag)]
///     #[setting(label = "On")]
///     pub on: bool,
///     #[packed(max = 3, at = 0)]
///     #[setting(label = "N", enabled_when = always, state = gate)]
///     pub n: u8,
/// }
///
/// fn main() {}
/// ```
#[cfg(feature = "derive")]
pub use crystalworkshop_ext_sdk_derive::Settings;

#[cfg(feature = "testing-bdd")]
#[doc(hidden)]
pub use cucumber;

#[cfg(feature = "testing-bdd")]
mod bdd;
#[cfg(feature = "testing-bdd")]
pub use bdd::{
    MAX_MS, MAX_WORLD_BYTES, Slow, Timer, after, before, note_finish, note_start, run_features,
    run_features_then, scenario_key,
};

/// Common imports for units.
pub mod prelude {
    pub use crate::abi::{self, level};
    pub use crate::datalog::{Book, Category, Entry};
    pub use crate::host::{Host, HostSlot, Requirements, Service, Unusable};
    pub use crate::image::Image;
    pub use crate::packed::{PackedRecord, TextEntry};
    pub use crate::param::Param;
    pub use crate::per_save::{Params, PerSave};
    pub use crate::sites::{Site, SiteKind};
    pub use crate::unit::{Init, InitError, InitResult};
}
