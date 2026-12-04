# crystalworkshop-ext-sdk

The SDK for **Crux extension units**: native DLL mods for the FINAL
FANTASY XIII trilogy (32-bit Windows; runs under Wine/Proton too). The
Crux host (`Crux.dll`) loads a unit that a mod's CrystalWorkshop Shard (`.cws`)
ships, from the Crux image PulseDepot merges (`active.crximg`), calls its `init` with a
service context (log, merged-container files, MinHook, persistent storage,
the shared Mod Settings menu, save events) and keeps it resident.

Licensed under either of MIT or Apache-2.0, at your option
(`LICENSE-MIT`, `LICENSE-APACHE`). No runtime dependency besides its own
derive crate.

## What a unit looks like

```rust
use crystalworkshop_ext_sdk::prelude::*;
use crystalworkshop_ext_sdk::sites;

const NEEDS: Requirements = Requirements {
    game: Some(abi::GAME_XIII),
    services: &[Service::Log],
    image: true,
};

crystalworkshop_ext_sdk::sites! {
    pub const SITES = {
        "BattleChara_GetHp" @ 0x0006_e2d0 = b"\x55\x8b\xec\x51\x89\x4d\xfc\xb9", call;
    }
}

fn start(init: &Init) -> InitResult {
    let host = init.host();
    host.require(&NEEDS).map_err(|_| InitError::UNUSABLE_CONTEXT)?;
    // ... verify SITES, register storage/settings, install hooks ...
    host.info(format_args!("my unit: ready"));
    Ok(())
}

crystalworkshop_ext_sdk::ff13_unit! { init: start }
```

`hello-unit` (in the repository's examples) is a complete unit with a verified call site, a
persisted `#[derive(PackedRecord)]` record and a settings page, plus tests
over the in-memory host. `hello-menu` adds one main-menu entry that opens a
notice window, in all three games.

## Building

```sh
cargo build -p hello-unit --target i686-pc-windows-gnu --profile host-dll
cargo run -p crystalworkshop-ext-sdk --example export_check -- \
    target/i686-pc-windows-gnu/host-dll/hello_unit.dll
```

* Target `i686-pc-windows-gnu`, `crate-type = ["cdylib"]` (add `"rlib"` to
  test the logic on your build machine).
* Keep `panic = "unwind"` in the shipping profile: `init`, `shutdown` and
  every SDK callback trampoline catch panics at the FFI boundary. With
  `panic = "abort"` a panic terminates the game.
* A unit exports exactly `init` and `shutdown`. No `DllMain` logic, no
  proxy exports; `export_check` verifies a built DLL.

## The pieces

| Module | What it gives a unit |
| --- | --- |
| `abi` | `#[repr(C)]` mirrors of `ff13_host.h`, `ff13_settings.h`, `ff13_save_events.h`; every struct and constant is compared against the headers by the crate's tests. |
| `host` | `Host`: a validated context copy (`Requirements`, `Unusable`), logging, merged-container reads, size/version-guarded service tables, `HostSlot` for later use. |
| `unit` | `ff13_unit!`, the `Init` scope (init-only services, `Init::register_settings`), host return codes, panic containment; `lifecycle!` declares the unit's host slot, `log` and `on_save`. |
| `sites` | `sites!` tables and the shared verification policy (below); `verify_logged` (log lines after the unit's tag) and `passes` (silent, to pick a build); `Relocs` and the `*_rebased` forms for executables Windows may load at another base. |
| `image` | The loaded image's bounds; `Code` (reads and writes by RVA) and `Ledger` (patch groups written all or nothing, restored at shutdown while they are the unit's). |
| `hooks` | All-or-nothing hook sets with rollback; enable/disable/remove later. |
| `storage` | Host storage regions in the mod's `mod-state.dat` (never the game's saves). |
| `packed` | The packed record format and `#[derive(PackedRecord)]`. |
| `settings` | `settings!` providers for the shared Mod Settings menu. |
| `save_events` | Save / load / new-game notifications. |
| `param` | `Param`: a lock-free whole-number setting for hook paths (clamped, change callback); bind it to the menu with `Builder::param_*`. |
| `per_save` | `PerSave`: settings and small state kept per save slot in host storage, keyed by the save events' profile and slot; `PerSave::open_in` is the whole `init` step. |
| `texts` | The Mod Settings menu's ZTR keys for a unit's own texts; catalog and container checks per game (LIGHTNING RETURNS has eight text locales); `texts::cli`, a unit's whole texts tool. |
| `menu` | Entries in the main menu of all three games (Steam): `add_main_entry`, a notice window on decide, help lines; one table shared by every unit in the process; `add_setting` is a stub that refuses every game (settings go through `settings!` providers); mod rows never reach the game's save write. |
| `shared` | One named shared section per process (`Shared<T>`, its lock, the `Header` version/size/game guard, `section_name`), for tables every unit sees. |
| `hub` | Shared hook points: the first unit hooks a game function, later units register behind it; handlers run in registration order, the first answer wins, otherwise the game's own code runs. |
| `gateway` | The script → unit gateway on `Party.callPartyNative`: a unit registers a four-character channel (`'CRUC'`) and answers scripts; any other op gets the game's own answer (0 for an unknown one). |
| `datalog` | Mod entries in XIII's Datalog: a `Book` of `auto_clip` records your mod ships, shown by the retail Datalog with its rows, NEW badges, "Datalog updated" notice and one page per unlock; the state follows the save slot in host storage, never the save. |
| `progress` | The scenario flag, the save point, "the game is finished" latched per save slot, and "the ending was reached", from the save events (XIII). |
| `log` | Allocation-free stack lines for hook paths; `Tag`, a unit's `name version` log prefix. |
| `pe` | Export-table checks. |
| `testing` | `FakeHost`: an in-memory host for unit tests; `FakeImage`: a sparse image for `Code`; `FakeGame`: a fake game for main-menu entries; `FakeDatalog`: a fake Datalog. |
| `win` | (Windows) live memory queries, `LiveCode` (the live image as `Code`), code writes, module pinning, shared sections. |

### Main-menu entries

`menu::add_main_entry(host, &Entry { label, help, on_select })` appends a
row to the game's main menu (the pause menu in XIII). The SDK verifies the
build, then redirects three places in the menu code: after the game adds
its rows (the mod rows are added with the game's own function), the decide
call (mod IDs, from `0x1000`, are answered there and never reach the code
that marks a command as seen in the save), and the help-line method (mod
IDs get their own text). The list holds 16 rows: 6 mod entries fit in XIII,
2 in XIII-2, 6 in LIGHTNING RETURNS.

Several units share the menu through one named shared section per process
(`menu::registry`): the first unit that registers writes the patches and
owns them; later units accept the patch sites only when they hold exactly
the owner's patches and add their records to the table. See
`examples/hello-menu`.

### Shared hook points

The host's MinHook takes one hook per function, and a `hook` site refuses
another component's detour, so two units cannot both hook the same game
function. A `hub` point solves that once per function:

* the points and their handlers live in one shared section per process
  (`Local\crystalworkshop-ext-sdk.hub.<layout>.<game>.<pid>`), guarded by magic,
  layout, size and game like the menu registry;
* `hub::Unit::claim` checks the function's entry. Retail bytes and no live
  owner: this unit installs the point's SDK detour (in its own all-or-nothing
  MinHook set) and records itself with `Claim::commit`. Exactly the owner's
  `jmp` there: this unit only registers. Anything else fails closed;
* `Unit::subscribe` registers a handler (a C-ABI dispatch of the unit's own
  SDK copy plus a value) for one key, or for every call. The owner's detour
  offers each call to the handlers **in registration order; the first that
  answers ends the chain; when nobody answers, the game's own code runs**;
* claiming pins the unit's DLL. On shutdown `Unit::release` removes its
  handlers and gives up the points it owns; the next unit that claims a
  point finds retail bytes again and installs, and the survivors' handlers
  stay. An owner whose hook vanished (its init failed) is replaced.

Points: `party.call_native` (the XIII gateway), and the UI layer's
`ui.window_open`, `ui.mission_title`, `ui.sublocation_title` and `ui.text_assign`.

### UI layer

`ui` changes the look of the game's UI while it runs, without editing any
shared layout file. `ui::open(init, code, memory, &[points…])` verifies the
game's GUI sites and takes the points the unit needs (hooks them, or chains
to their owner); then:

* **window skins**: `ui::on_window(&unit, resolver)`. A message window
  opens by its 16-byte name (not NUL-terminated at 16 characters; a longer
  key is cut at 16). The owner works out the layout the game gives it
  (gr_syswin2 when the GuiManager selects it, else gr103), asks the
  resolvers in registration order and paints the first answer's `Skin`;
  when nobody answers, every part the layer painted gets its retail colours
  back;
* **banner skins**: `ui::on_banner(&unit, resolver)`, the same for the
  mission title (gr_mission3) and the sub-location title card
  (gr_sublocation) by their ZTR keys; retail banners keep their look.
  `ui::show_mission_title` / `ui::show_sublocation_title` show one from
  native code (on the game thread);
* **served texts**: `ui::serve_texts(&unit, b"$m_my_dyn_", provider)`.
  Any GUI text that asks for a key with that prefix gets the provider's
  UTF-8 text, converted to the game's font bytes (or copied as it is after
  `TextOut::font_bytes`). Overlapping prefixes are refused.

A skin is a list of `PartColours`: a part's retail fingerprint (layout,
id, kind, texture, source rectangle, retail corners) and its new corners
(`0xAARRGGBB`; nine-grid order TL, BL, TR, BR). `ui::recolour(retail, rgb)`
keeps each corner's alpha and relative brightness and swaps the hue. The
painter writes a part only when it holds its retail colours or the ones the
layer itself wrote; another mod's colours are never overwritten. Colours
live in the shared loaded layout, so they apply to the layout, not to one
window. `testing::FakeGui` and `testing::FakeBanners` test resolvers and
skins on the host. Shutdown: `ui::close`.

Hook order: on XIII, Crux checks `GuiResourceString::Assign` for its Mod
Settings menu before the early units run, so the `ui.text_assign` owner
hooks it afterwards. Anything that verifies Assign as a retail `hook` site
after that fails closed; list it as a `call` site to call through the
detour. XIII only for now (XIII-2 and LIGHTNING RETURNS: named slots, not
located).

### Script gateway

A game script calls `Party.callPartyNative(op, version, query, a, b)`; the
party manager's dispatcher knows ops 1..=9 and answers 0 to any other.
`gateway::open(init, code, memory, &[(*b"CRUC", handler)])` takes the
gateway (hooks it, or chains to its owner) and registers the channel
`'CRUC'`: a script call with that op gets the handler's
`i32`. Any other op, and any channel nobody registered, runs the game's
code, so a script that asks a missing unit gets 0 and keeps its retail
behaviour. One handler per channel; handlers run on the script thread
under no lock, and a panic falls back to the game's answer. A unit with its
own MinHook set takes the gateway into it with `hub::Unit::claim` /
`Claim::commit` and `gateway::register`. Shutdown: `gateway::close`.
XIII only for now (XIII-2 and LIGHTNING RETURNS: named slots, not located).

### Game progress

`progress::Progress` is a per-save `Adapter` (or a bit a unit keeps in its
own record) for "the game is finished". XIII's clear save is the save point
`sp_chpt_lasd_00` with the scenario flag (Work[0]) at 21600, the value the
final save rolls back to after the ending; the scenario alone matches a
pre-final-battle save. `Progress::on_event(store, event, game)` latches it
on the `SAVE_BEGIN` of a clear save (before the capture) and on a `LOADED`
clear save without a record (one made before the mod), keeps it in every
later save of that play-through, and clears it on `NEW_GAME`.
`progress::natives` verifies the two retail getters it reads
(`DatabasePartyManager_GetScriptWork`,
`DatabasePartyManager_GetCurrentSavepointName`);
`Snapshot::ending_reached` is the live state between the ending (flag
1000000) and the final save. No game hook, no save write.

### Datalog entries

`datalog::Book::new(unit, &ENTRIES)` declares a unit's Datalog entries
(XIII). Each `Entry { record, category, clip, pages }` is an ordinary
`auto_clip` record your mod ships (title, picture, body keys `$…p0`,
`$…p1`, …). `Book::open_in(init, &opening)` verifies the build, registers
the entries and opens the per-save store `<unit>.datalog.per_save`; the
`on_save` handler of `opening` calls `Book::on_event`. The retail Datalog
then shows the entries like its own: the category row, the NEW badges
(pause menu, category, entry), the "Datalog updated" notice, and only the
unlocked pages, in key order.

* **Unlock from a script** with the retail natives and a page name:
  `White.setAutoClipOpenFlagById("atc_1050#2", true)` unlocks page 2
  (`#1`..`#10`), `false` locks it, `getAutoClipOpenFlagById("atc_1050#2")`
  tests it; the game posts the notice itself. Without your unit the game
  finds no record of that name and writes nothing. Never use the plain
  forms (`"atc_1050"`, `setAutoClipOpenFlag(cat, idx, …)`) for a mod
  entry: without the unit they would write the save.
* **Unlock from native code** with `Book::unlock`, `Book::lock` and
  `Book::close` (on the game thread); `Book::pages` and `Book::is_read`
  read the state. A new page shows NEW again.
* **Categories**: `Category::Retail(0..=6 | 10..=13)` shares a retail
  category by clip index (above the clips the game uses there, below 64);
  `Category::Own(8 | 9 | 15)` owns a category retail never shows. The first
  unit to claim one keeps it and ships its `$m_atcl_catNN` /
  `$m_atcl_catNNh` texts; a second claim is refused. Chapters (7) and
  Enemy Intel (14) take no mod entries.
* **The save is never written.** Loading a slot restores that slot's pages,
  a new game clears them, and removing the mod leaves the retail Datalog.

The Datalog reads the save's masks directly in several places, so the SDK
redirects 17 calls and changes 4 operands, each verified byte for byte
(`datalog::profiles`). The first unit writes them and pins itself; later
units accept exactly the owner's patches and only register. A mismatch
anywhere installs nothing. At the first Datalog opening each entry is
checked against the game's record of its name; a missing record turns the
entry off. `testing::FakeDatalog` drives the Datalog's code paths on the
host. XIII only (XIII-2 and LIGHTNING RETURNS: named slots, not located).

### Settings (all three games)

The Configuration screens of FINAL FANTASY XIII, XIII-2 and LIGHTNING
RETURNS carry Crux's shared Mod Settings menu. A unit adds its settings
with a `settings!` provider for one game (`game: GAME_XIII`, `GAME_XIII_2`
or `GAME_LR`; `game: 0` does not compile, since the menu shows only the
running game's providers) and ships the provider's texts in its container.
Register it in `init` with `Init::register_settings`. `menu::add_setting`
is a stub kept for older units: it refuses every game with
`MenuError::SettingsProvider` (since 0.4.0 the SDK has no Configuration-list
hooks). See `examples/hello-menu`.

### A unit's init and shutdown

The steps every unit repeats are SDK helpers, with parameters for what
differs between units and builds:

```rust,ignore
crystalworkshop_ext_sdk::lifecycle! { host: HOST, store: crate::settings::STORE }
const TAG: Tag = Tag::new("my unit", env!("CARGO_PKG_VERSION"));
static PATCHES: Ledger = Ledger::new(TAG, log);

fn start(init: &Init) -> InitResult {
    HOST.set(init.host());
    let code = unsafe { LiveCode::new(init.host().image()) };
    if !sites::verify_logged(init.host(), TAG, "core", SITES, &code, &LiveMemory) {
        return Err(InitError::REFUSED);
    }
    PATCHES.write_group(&code, &patches()).map_err(|_| InitError::HOOK_FAILED)?;
    let events = STORE.open_in(init, &Opening {
        tag: TAG, log, on_save, default_slots: 99, subject: "settings", plural: true,
    });
    let menu = init.register_settings(TAG, menu::ID, menu::query);
    // ... log the summary with `events` and `menu`
    Ok(())
}
// shutdown: PATCHES.restore_all(&code)
```

`verify_logged` takes a scope (a group, or an edition and a group) for
units with several builds; `passes` picks the build without logging.
Tests use `testing::FakeImage` for `Code`.

### Site policy

Verify every address before touching anything. What a unit does with a
site decides what is accepted:

* `call` — the unit only calls the function: the retail bytes, or another
  component's entry detour (`E9 rel32` or `FF 25 [abs32]` at the entry,
  every later verified byte retail, destination outside the main image in
  committed executable memory). Calls chain through the detour.
* `hook` — the unit hooks or redirects it: retail bytes only; another
  component's detour is reported as occupied and never overwritten.
* `anchor` — code or data read or patched by value: retail bytes only.

Anything else is a different executable: fail closed and leave the game
untouched.

**Relocated images.** FINAL FANTASY XIII-2 and LIGHTNING RETURNS are
relocatable (`DYNAMIC_BASE`): Windows may load them at another base, and the
loader then moves every absolute address in their code (`mov eax,[global]`,
`push offset`, vtable pointers). When a table's bytes hold such addresses,
list them in a `sites::Relocs` (the base the bytes were read at, and the RVA
of each relocated dword, as the executable's `.reloc` lists them) and verify
with `verify_logged_rebased` / `passes_rebased`; `check_relocs` in a `const`
assertion keeps the list inside the table. Compute every address you use as
the loaded base plus an RVA. `testing::FakeImage::relocate` loads a test
image at another base.

```rust
use crystalworkshop_ext_sdk::sites::Relocs;
// A `mov eax,[global]` at RVA 0x44f23: its address operand is at RVA 0x44f24.
const RELOCS: Relocs = Relocs::new(0x0040_0000, &[0x0004_4f24]);
// sites::verify_logged_rebased(host, TAG, "core", SITES, &RELOCS, &code, &LiveMemory)
```

### Packed records

Byte 0 is the format version; numeric fields follow LSB-first in frozen
order, each `value - min` in `ceil(log2(max - min + 1))` bits; an optional
text tail of `(section, key, value)` entries follows. Never reorder or
resize released fields: bump `schema` and migrate.

```rust
#[derive(crystalworkshop_ext_sdk::PackedRecord)]
#[packed(version = 1, schema = 2, migrate = from_schema_1)]
struct Options {
    #[packed(default = 1, max = 11)]
    destination: u8,
    verbose_log: bool,
    #[packed(text)]
    text: Vec<crystalworkshop_ext_sdk::packed::TextEntry>,
}
```

### Per-save settings

`per_save::PerSave` keeps a unit's settings with the player's save slot,
in one host storage region (`<unit-id>.per_save`); the game's saves are
never read or written. `per_save::Params` adapts a set of `Param`s (one of
them the per-slot *Enabled*); implement `per_save::Adapter` for other state.

| Moment | What happens |
| --- | --- |
| process start | defaults, everything off |
| menu edits | memory only |
| `SAVE_BEGIN` | the state is captured per operation id (at most 64 pending) |
| `SAVED` | that capture is written (revision-checked batch, one retry when the header is unchanged) and flushed |
| `SAVE_FAILED` | the capture is discarded |
| `LOADED` | queued writes finish, then the slot's record is restored; no record: defaults, off |
| `NEW_GAME` | memory is kept |
| invalid slot/profile | logged; a load restores defaults, off; never slot 0 |

The region is a 32-byte header (`FF13SLOT`, container 1, layout hash, slot
count, record size, profile capacity 16, profiles in use, flags, CRC-32), a
16 × 32-byte profile directory and fixed records at
`544 + (profile × slots + slot) × record`. A record is a flag byte (valid,
Enabled, version), the payload and a CRC-32 over the profile, slot, flags
and payload. A region of another layout is never read or written.
`PerSave::import` seeds a region never written once (e.g. from a legacy
file), in batches of at most 64 KiB.

```rust
use crystalworkshop_ext_sdk::{param::Param, per_save::{Params, PerSave}};
static ENABLED: Param = Param::flag("Enabled", false);
static LEVEL: Param = Param::new("Level", 3, 1, 9);
static PARAMS: Params = Params::new(1, &ENABLED, &[&LEVEL]);
static STORE: PerSave = PerSave::new("example.unit", &PARAMS);
// init: STORE.open(init.storage(&STORE.region_id().unwrap())?, slot_count);
//       save-event handler: |event| STORE.on_event(event)
```

## Host contract

The C headers of the Crux host (`ff13_host.h` and the settings and
save-event headers it includes) are the contract; this crate mirrors them
and fails its tests on drift (`src/header.rs`). Fields are only ever
appended: check `version` and use `size` (which `Host` does for you).
