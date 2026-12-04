# Changelog

All notable changes to this project are documented here. The format is
based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the
project follows [Semantic Versioning](https://semver.org/).

## [Unreleased]

## [0.7.0] - 2026-12-03

### Added

- `Host::debug` next to `info` / `warn` / `error` (`level::DEBUG`), and the
  host's log level: `log::enabled(level)`, `Host::enabled`, `log_enabled`
  from `lifecycle!`, and `log::write` for a raw `LogFn`. The host publishes
  the most verbose level it writes in the `CRUX_LOG_LEVEL` environment
  variable (`log::LEVEL_ENV`; Crux sets it from `[log] level` in Crux.ini,
  default 2, debug is 3); a host that does not set it keeps debug off. This environment channel stays until the next host ABI bump, which adds a log-level field.
  `Host::log_fmt`, `log`, `log_bytes` and the level helpers skip a line the
  host would drop before formatting it. `FakeHost::set_log_level` picks the
  level in tests (a new fake host writes everything).
- The crates are renamed to `crystalworkshop-ext-sdk` and
  `crystalworkshop-ext-sdk-derive` (repository
  `hectormiguel1/crystalworkshop-extension-sdk`). Versions
  `0.2.0`–`0.6.0` ship together as `0.7.0`.
- `#[derive(Settings)]`: a settings struct emits the in-game rows, the
  per-save or global record, and the `.cwset` manifest
  (`manifest::SECTION`). New with it: `derived` / `derived_global`,
  the `per_save` new-game seed (`per_save_seed`, `NEW_GAME_PROFILE`),
  and `texts::with_ids`.
- `texts::check_codepage` / `texts::is_encodable`: whether a menu
  string fits a text locale's ZTR page (feature `codepage`).
- Feature `testing-bdd`: `small_world!`, `before`, `after`, `Timer`,
  and the `CRUX_BDD_FEATURE` runner variable.
- Both crates are on crates.io: `crystalworkshop-ext-sdk = "0.7"` and
  `crystalworkshop-ext-sdk-derive = "0.7"`.
- `examples/manifest_dump.rs`: dump a unit DLL's `.cwset` manifest.

## [0.5.0] - 2026-10-25

### Added

- `shared`: one named shared section per process for tables every unit
  sees: `Shared<T>` with its lock and `Guard`, a `Header` (magic, layout,
  size, game) whose `prepare` refuses another layout or game, and
  `section_name(kind, layout, game, pid)`.
- `hub`: shared hook points. The first unit that claims a point hooks the
  game function (`Unit::claim`, `Claim::commit`); later units find exactly
  the owner's detour and only register (`Unit::subscribe`). Handlers run in
  registration order and the first answer wins; when nobody answers, the
  game's own code runs. Claiming pins the unit; `Unit::release` gives up
  its handlers and points on shutdown, and the next claimer reinstalls. A
  foreign detour, another build or a section of another layout fails
  closed. Points: `party.call_native`, `ui.window_open`,
  `ui.mission_title`, `ui.sublocation_title` and `ui.text_assign` (XIII).
- `gateway`: the script → unit gateway on XIII `Party_CallNative`.
  A unit registers a four-character channel with a handler
  (`gateway::open`, `gateway::register`); a script's
  `Party.callPartyNative(channel, …)` gets the handler's value, and any
  other op or unknown channel gets the game's own answer (0). XIII-2 and
  LIGHTNING RETURNS: named slots, not located yet.
- `ui`: a UI layer shared by every unit in the process (XIII; XIII-2 and
  LIGHTNING RETURNS: named slots, not located yet). `ui::open` verifies
  the game's GUI sites and takes the points a unit needs.
  - Window skins (`ui::on_window`): a resolver gives a message window,
    chosen by its 16-byte name, a `Skin` of `PartColours` (a part's retail
    fingerprint and its new corner colours), painted into the layout the
    game gives the window (gr103, or gr_syswin2 when the game selects it).
    The first resolver that answers wins; when none does, every painted
    part gets its retail colours back.
  - Banner skins (`ui::on_banner`) for the mission title and the
    sub-location title card, by their ZTR keys; retail banners keep their
    look. `ui::show_mission_title` and `ui::show_sublocation_title` show a
    banner from native code.
  - Served texts (`ui::serve_texts`): a unit reserves a key prefix (`$` and
    at least five more bytes, never overlapping another unit's) and its
    provider's UTF-8 text replaces the key, converted to the game's font
    bytes (or copied as it is with `TextOut::font_bytes`).
  - The painter writes a part only when it holds its retail colours or the
    layer's own; another mod's colours are never overwritten.
    `ui::recolour` derives a skin's corners from the retail ones.
  - `testing::FakeGui` and `testing::FakeBanners` for host tests.
- `datalog`: mod entries in FINAL FANTASY XIII's Datalog. A `Book` of
  `Entry`s (an `auto_clip` record the mod ships: category, clip index,
  pages) is shown by the retail Datalog like its own entries: the category
  row, the NEW badges of the pause menu, the category and the entry, the
  "Datalog updated" notice, and only the unlocked pages, in key order.
  - Scripts unlock pages with the retail natives and a page name,
    `setAutoClipOpenFlagById("atc_1050#2", true)` (`#1`..`#10`); without
    the unit the game finds no such record and writes nothing. Native code
    uses `Book::unlock`, `Book::lock` and `Book::close`.
  - The state lives in the process's shared Datalog section and, per save
    slot, in the unit's host storage region `<unit>.datalog.per_save`; a
    new game clears it. The save is never written.
  - Categories 8, 9 and 15 (never shown by retail) can be owned by one
    unit each: the first claim wins, a second is refused. Chapters (7) and
    Enemy Intel (14) take no mod entries.
  - The first unit writes the 21 verified patches (17 call redirects, the
    category order operand, the row count, the skip of category 9 and the
    badge refresh bound) and pins itself; later units accept exactly the
    owner's patches. A mismatch anywhere installs nothing.
  - XIII-2 and LIGHTNING RETURNS: named slots, not located yet.
  - `testing::FakeDatalog` for host tests.
- `progress`: the scenario flag, the save point, "the game is finished"
  (XIII's clear save `sp_chpt_lasd_00` at scenario 21600, latched per save
  slot through `PerSave` and the save events; cleared by a new game) and
  "the ending was reached". `progress::natives` verifies the two retail
  getters it reads. No game hook, no save write.

### Changed

- `menu::registry::{Shared, Guard}` are now `shared::{Shared, Guard}`
  (same types; the menu section's name and layout 1 are unchanged).

## [0.4.0] - 2026-10-24

### Added

- Helpers for the steps every unit's `init` and `shutdown` repeat:
  - `lifecycle!` declares the unit's host slot, `log` (a `log::LogSink`)
    and `on_save` (the save-event handler of its `PerSave`);
  - `log::Tag`: a unit's `name version` log prefix, used by every helper;
  - `image::Code` (reads and writes by RVA) and `image::Ledger`: patch
    groups written all or nothing (`write_group` returns the RVA that
    failed) and put back at shutdown while they still hold the unit's
    bytes (`restore_all`);
  - `sites::verify_logged`: verification with log lines after the tag and
    an optional scope (a group, or an edition and a group); found and
    expected bytes are shown in full. `sites::passes` checks silently, to
    pick one of several builds;
  - `per_save::PerSave::open_in` with `per_save::Opening`: registers the
    region and the save-event handler, takes the host's slot count (else
    the unit's `default_slots`) and logs what is missing;
  - `unit::Init::register_settings`: registers a `settings!` provider or
    logs why not;
  - `win::LiveCode`: the live image as `Code`;
  - `testing::FakeImage`: a sparse image for `Code` in tests (chosen or
    all writes fail, writes counted).
- `texts::LR_LOCALES` and `texts::locales(game)`: LIGHTNING RETURNS has
  eight text locales (it stores uk, ru and ck as us). `texts::problems_for`
  and `texts::missing_for` check one game's locales.
- `texts::cli` and `texts::run_cli`: a unit's whole texts tool
  (`unit_strings DUMP.tsv | --json`) in one call.
- The game's running text locale: `Host::text_locale()` returns a
  `host::Locale` (a `texts::LOCALES` column: `code`, `column`, `text`),
  folded as the game shows it (uk and ru as us; XIII-2 and LIGHTNING
  RETURNS also ck as us). `None` while the game has not chosen it yet
  (after every unit's early `init`) and from an older host. Host ABI:
  `FF13HostContext.text_locale` (`FF13TextLocaleFn`, the engine index or
  `FF13_TEXT_LOCALE_UNSET`) is appended at offset 64; the context is 68
  bytes on x86, and a 64-byte context from an older host reads it as
  absent.

### Changed

- `per_save::LogSink` is now defined as `log::LogSink` (same type).

### Removed

- The Configuration-list settings engine that no game used since 0.3.0:
  `menu::add_setting` is a stub returning `MenuError::SettingsProvider`
  (another game: `UnsupportedGame`); `set_setting_help` and
  `remove_setting` answer `UnknownSetting`, `setting_capacity` is `None`.
  Removed: `menu::profiles::{LR_SETTINGS_STEAM, SETTINGS_PROFILES,
  SettingsProfile, SettingsLayout, settings_for_game}`, the settings section
  in `menu::registry` (`SettingRecord`, `SettingsTable`, `SettingsRegistry`,
  `settings_section_name` and their constants) and the fake game's LIGHTNING
  RETURNS Configuration list (`FakeGame::open_config` and the other
  `config_*` methods, `settings_profile`, `settings_registry`,
  `restore_defaults`, `testing::ConfigWidget`, and the `FakeGameLog`
  fields `config_writes`, `retail_config_help`, `retail_renders`,
  `sounds`). The row types (`Setting`, `SettingKind`, `SettingId`,
  `KindError`, `SettingEvent`) stay.

## [0.3.0] - 2026-10-24

### Changed

- `settings!` needs one game: `game: GAME_XIII`, `GAME_XIII_2` or
  `GAME_LR`. `game: 0` (every game) is now a compile error. Crux's Mod
  Settings menu shows only the running game's providers and hides a
  provider that answers every game; a unit for several games declares one
  provider per game. New: `settings::single_game`.
- `menu::add_setting` refuses LIGHTNING RETURNS with
  `MenuError::SettingsProvider`, as it already did for XIII and XIII-2:
  the Configuration list of all three games is Crux's Mod Settings menu,
  fed by `settings!` providers. `setting_capacity` is `None` for every game
  and `menu::profiles::SETTINGS_PROFILES` is empty
  (`LR_SETTINGS_STEAM` stays as the record of the verified build).
- `examples/hello-menu`: the "Hello notice" setting is a `settings!`
  provider for LIGHTNING RETURNS (Configuration → Mod Settings), still
  kept in host storage.
- `texts`: a control whose text has no entry is hidden by the menu (and
  named in Crux's log) rather than shown as "Unavailable".

## [0.2.1] - 2026-10-22

### Added

- `menu::add_setting`: rows in LIGHTNING RETURNS' Configuration list
  (Steam build). A row has a label, a help text, a kind
  (`SettingKind::Toggle`, `Choice` or `Range`) and the unit's `get` and
  `set` functions; confirming the row moves it to the next value. The
  game's own rows, its configuration and the saves are never touched:
  keep the value in your host storage region. Also `set_setting_help`,
  `remove_setting`, `setting_capacity` (3 rows) and
  `menu::profiles::LR_SETTINGS_STEAM`. XIII and XIII-2 refuse with
  `MenuError::SettingsProvider`: use a `settings!` provider there.
- `testing::FakeGame`: a fake Configuration list for LIGHTNING RETURNS
  (`open_config`, `config_select`, `config_decide`, `config_row`, ...)
  and `testing::ConfigWidget`.
- `examples/hello-menu`: a "Hello notice" row in LIGHTNING RETURNS'
  Configuration list, kept in host storage.
- The guide page "Main-menu entries" covers settings rows.

### Fixed

- LIGHTNING RETURNS main-menu help: the game's help line skips a text
  whose first 15 bytes match the one shown, so the SDK now sets an empty
  text first (as in FINAL FANTASY XIII).

## [0.2.0] - 2026-10-22

### Added

- `menu`: entries in the main menu (the pause menu in FINAL FANTASY XIII)
  of FINAL FANTASY XIII, XIII-2 and LIGHTNING RETURNS (Steam builds):
  `add_main_entry`, `Selected::show_message` and `set_help`, `remove`,
  `capacity`. Every unit in the process shares one table and the first
  unit owns the game patches; choosing a mod entry never writes the
  game's saves. `menu::profiles` lists the verified builds.
- `testing::FakeGame`: a fake game for main-menu tests.
- `win::module_base`, `win::process_id`, `win::map_shared`.
- `examples/hello-menu`: a unit with one main-menu entry that opens a
  notice window.
- The guide page "Main-menu entries".

## [0.1.0] - 2026-10-21

First public release.

### Added

- `crystalworkshop-ext-sdk`: the Crux host ABI (`abi`), the validated host
  context (`host`), the `init`/`shutdown` exports (`ff13_unit!`, `unit`),
  byte-verified sites with the call/hook/anchor policy (`sites!`,
  `sites`), all-or-nothing hook installs (`hooks`), host storage regions
  (`storage`), packed records (`packed`), Mod Settings providers
  (`settings!`, `settings`), lock-free settings values (`param`), save
  events (`save_events`), per-save state (`per_save`), menu texts
  (`texts`), allocation-free log lines (`log`), export-table checks
  (`pe`), an in-memory test host (`testing`) and Windows helpers (`win`).
- `crystalworkshop-ext-sdk-derive`: `#[derive(PackedRecord)]`.
- `examples/hello-unit`: a complete example unit with tests.
- `export_check`: verifies that built DLLs export exactly `init` and
  `shutdown`.
- The guide in `docs/`.

[Unreleased]: https://github.com/hectormiguel1/crystalworkshop-extension-sdk/compare/v0.7.0...HEAD
[0.7.0]: https://github.com/hectormiguel1/crystalworkshop-extension-sdk/compare/v0.5.0...v0.7.0
[0.5.0]: https://github.com/hectormiguel1/crystalworkshop-extension-sdk/compare/v0.4.0...v0.5.0
[0.4.0]: https://github.com/hectormiguel1/crystalworkshop-extension-sdk/compare/v0.3.0...v0.4.0
[0.3.0]: https://github.com/hectormiguel1/crystalworkshop-extension-sdk/compare/v0.2.1...v0.3.0
[0.2.1]: https://github.com/hectormiguel1/crystalworkshop-extension-sdk/compare/v0.2.0...v0.2.1
[0.2.0]: https://github.com/hectormiguel1/crystalworkshop-extension-sdk/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/hectormiguel1/crystalworkshop-extension-sdk/releases/tag/v0.1.0
