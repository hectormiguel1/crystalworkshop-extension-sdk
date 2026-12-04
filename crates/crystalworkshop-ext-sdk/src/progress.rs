//! Game progress: the scenario flag, the save point, "the game is
//! finished" kept per save slot, and "the ending was reached".
//!
//! Built only from the host's save events ([`crate::save_events`]) and two
//! retail getters; no game hook and no save write. XIII (retail
//! `/ffxiiiimg.exe`, read 2026-10-25):
//!
//! | Read | Native | What |
//! | --- | --- | --- |
//! | [`Game::scenario`] | `DatabasePartyManager_GetScriptWork(0)` `00b67f90` | Work\[0\], the scenario flag (cdecl, index < 0x200; the party manager `[0282b230]` must exist) |
//! | [`Game::savepoint`] | `DatabasePartyManager_GetCurrentSavepointName(out)` `00b69af0` | the 16-byte save point name (party manager `+0xc80`) |
//!
//! Both take the party manager's recursive lock (`0049d1a0`, owner-thread
//! checked), so they are safe inside a save event.
//!
//! # What "finished" is
//!
//! The ending sets the scenario flag to [`SF_EV_FFXIII_END`] (z106
//! `sfCallEnding`), then the final save rolls it back to
//! [`SF_EV_LASD_290_END`], the value of a save made just before the last
//! battle, and saves at [`CLEAR_SAVE_POINT`], the only save at that point
//! (z029 `sfLastSave` → `sfEventSaveFFXIIIEND`). So **a clear save is the
//! save point `sp_chpt_lasd_00` with Work\[0\] = 21600**
//! ([`Snapshot::is_clear_save`]); the scenario alone cannot tell it from a
//! pre-Orphan save.
//!
//! A later save elsewhere carries no retail marker, so [`Progress`]
//! latches "finished" into the unit's per-save record ([`crate::per_save`]):
//!
//! | Event | [`Progress::on_event`] |
//! | --- | --- |
//! | `SAVE_BEGIN` | a clear save latches *before* the store captures |
//! | `LOADED` | the slot's record is restored; then a clear save without a record (made before the mod) latches |
//! | `NEW_GAME` | not finished |
//! | anything else | the store's own handling |
//!
//! Once latched, every later save of that play-through carries it.
//! [`Progress::set_finished`] serves an explicit choice (a Mod Settings
//! switch for old clear saves that were saved again elsewhere).
//!
//! [`Snapshot::ending_reached`] is the live state between the ending and
//! the final save (the scenario flag at [`SF_EV_FFXIII_END`]).
//!
//! ```
//! use crystalworkshop_ext_sdk::per_save::PerSave;
//! use crystalworkshop_ext_sdk::progress::Progress;
//! static PROGRESS: Progress = Progress::new();
//! static STORE: PerSave = PerSave::new("example.progress", &PROGRESS);
//! // init: STORE.open(region, slots); register a save-event handler that
//! // calls PROGRESS.on_event(&STORE, event, &natives).
//! assert!(!PROGRESS.finished());
//! ```
//!
//! XIII-2 and LIGHTNING RETURNS have named slots ([`sites`]) but no clear
//! rule yet.
use crate::abi::{GAME_LR, GAME_XIII, GAME_XIII_2, SaveEvent};
use crate::host::Host;
use crate::image::Code;
use crate::log::Tag;
use crate::per_save::{Adapter, Body, PerSave, fnv1a};
use crate::save_events::EventKind;
use crate::sites::{Memory, Site, verify_logged};
use core::sync::atomic::{AtomicBool, Ordering};

/// `SF_EV_FFXIII_END`: the scenario flag the ending sets.
pub const SF_EV_FFXIII_END: u32 = 1_000_000;
/// `SF_EV_LASD_290_END`: the scenario flag of the clear save (and of a
/// save just before the last battle).
pub const SF_EV_LASD_290_END: u32 = 21_600;
/// The save point of the clear save.
pub const CLEAR_SAVE_POINT: &str = "sp_chpt_lasd_00";

/// A save point name: 16 bytes, NUL-padded (not terminated at 16).
pub type SavePoint = [u8; 16];

/// The live game state progress reads (the game, or a fake in tests).
pub trait Game {
    /// Work\[0\], the scenario flag (`None`: no party manager).
    fn scenario(&self) -> Option<u32>;
    /// The current save point name (`None`: no party manager).
    fn savepoint(&self) -> Option<SavePoint>;
}

/// One reading of the game state.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Snapshot {
    /// [`Game::scenario`].
    pub scenario: Option<u32>,
    /// [`Game::savepoint`].
    pub savepoint: Option<SavePoint>,
}

impl Snapshot {
    /// Read `game`.
    pub fn of(game: &dyn Game) -> Snapshot {
        Snapshot {
            scenario: game.scenario(),
            savepoint: game.savepoint(),
        }
    }

    /// The save point as text (`None`: unread or not UTF-8).
    pub fn savepoint_name(&self) -> Option<&str> {
        let name = self.savepoint.as_ref()?;
        let end = name.iter().position(|&b| b == 0).unwrap_or(name.len());
        core::str::from_utf8(&name[..end]).ok()
    }

    /// The game's clear save: [`CLEAR_SAVE_POINT`] at [`SF_EV_LASD_290_END`].
    pub fn is_clear_save(&self) -> bool {
        self.scenario == Some(SF_EV_LASD_290_END)
            && self.savepoint == Some(name16(CLEAR_SAVE_POINT))
    }

    /// Between the ending and the final save.
    pub fn ending_reached(&self) -> bool {
        self.scenario == Some(SF_EV_FFXIII_END)
    }
}

/// `text` as a save point name (cut at 16 bytes).
pub fn name16(text: &str) -> SavePoint {
    let mut out = [0u8; 16];
    let n = text.len().min(16);
    out[..n].copy_from_slice(&text.as_bytes()[..n]);
    out
}

/// "The game is finished", latched per save slot (an [`Adapter`]: keep it
/// in its own [`PerSave`], or put [`Progress::finished`] into the unit's
/// own record).
#[derive(Debug)]
pub struct Progress {
    finished: AtomicBool,
}

impl Progress {
    /// Not finished; usable in a `static`.
    pub const fn new() -> Progress {
        Progress {
            finished: AtomicBool::new(false),
        }
    }

    /// Whether the play-through is finished.
    pub fn finished(&self) -> bool {
        self.finished.load(Ordering::Acquire)
    }

    /// Set it (an explicit choice; the save events keep it per slot).
    pub fn set_finished(&self, on: bool) {
        self.finished.store(on, Ordering::Release);
    }

    /// The latch of one event, for a unit that keeps the bit in its own
    /// record: call it before capturing a `SAVE_BEGIN` and after restoring
    /// a `LOADED`. `true` when it latched now.
    pub fn latch(&self, kind: EventKind, game: &dyn Game) -> bool {
        let at = matches!(kind, EventKind::SaveBegin | EventKind::Loaded);
        if !at || self.finished() || !Snapshot::of(game).is_clear_save() {
            return false;
        }
        self.set_finished(true);
        true
    }

    /// The whole save-event step over `store` (whose adapter is this
    /// progress, or keeps [`Progress::finished`]); returns its status.
    pub fn on_event(&self, store: &PerSave, event: &SaveEvent, game: &dyn Game) -> i32 {
        let kind = event.event_kind();
        if kind == Some(EventKind::SaveBegin) {
            self.latch(EventKind::SaveBegin, game);
        }
        let status = store.on_event(event);
        if kind == Some(EventKind::Loaded) {
            self.latch(EventKind::Loaded, game);
        }
        status
    }
}

impl Default for Progress {
    fn default() -> Self {
        Self::new()
    }
}

impl Adapter for Progress {
    fn version(&self) -> u8 {
        1
    }
    fn payload_bytes(&self) -> usize {
        1
    }
    fn layout_hash(&self) -> u32 {
        fnv1a(b"crystalworkshop-ext-sdk.progress: finished")
    }
    fn capture(&self) -> Body {
        Body {
            enabled: true,
            payload: vec![u8::from(self.finished())],
        }
    }
    fn restore(&self, body: Option<&Body>) {
        let on = body
            .and_then(|b| b.payload.first())
            .is_some_and(|b| b & 1 != 0);
        self.set_finished(on);
    }
    fn new_game(&self) {
        self.set_finished(false);
    }
}

/// `DatabasePartyManager_GetScriptWork` (`00b67f90`): `cmp [0282b230], 0`,
/// the index bounds assert, then the locked read of `+0xd20 + 4 * i`.
const GET_SCRIPT_WORK: [u8; 32] = [
    0x55, 0x8b, 0xec, 0x83, 0xec, 0x14, 0x83, 0x3d, 0x30, 0xb2, 0x82, 0x02, 0x00, 0x75, 0x14, 0x6a,
    0x00, 0x68, 0x1b, 0x05, 0x00, 0x00, 0x68, 0x68, 0xee, 0x5b, 0x02, 0xe8, 0xd0, 0xdd, 0xd3, 0xff,
];
/// `DatabasePartyManager_GetCurrentSavepointName` (`00b69af0`): the lock
/// of `[0282b230] + 0x27210`, then 16 bytes from `+0xc80` to `out`.
const GET_SAVEPOINT: [u8; 32] = [
    0x55, 0x8b, 0xec, 0x83, 0xec, 0x10, 0x6a, 0x00, 0x8b, 0x0d, 0x30, 0xb2, 0x82, 0x02, 0x81, 0xc1,
    0x10, 0x72, 0x02, 0x00, 0xe8, 0x97, 0x36, 0x93, 0xff, 0xa1, 0x30, 0xb2, 0x82, 0x02, 0x05, 0x80,
];
/// The party manager pointer (VA; RVA `0x0242b230`).
pub const PARTY_MANAGER: usize = 0x0282_b230;

crate::sites! {
    /// The XIII Steam getters (verified against the retail executable 2026-10-25).
    pub const XIII_SITES = {
        "DatabasePartyManager_GetScriptWork" @ 0x0076_7f90 = GET_SCRIPT_WORK, call;
        "DatabasePartyManager_GetCurrentSavepointName" @ 0x0076_9af0 = GET_SAVEPOINT, call;
    }
}

/// The getters of `game` (`None`: not located for that game).
pub fn sites(game: u32) -> Option<&'static [Site]> {
    match game {
        GAME_XIII => Some(XIII_SITES),
        // Named slots: no clear rule for XIII-2 and LIGHTNING RETURNS yet.
        GAME_XIII_2 | GAME_LR => None,
        _ => None,
    }
}

/// The verified getters of the running game.
#[derive(Clone, Copy, Debug)]
pub struct Natives {
    #[cfg_attr(not(all(windows, target_arch = "x86")), allow(dead_code))]
    base: usize,
}

#[cfg(all(windows, target_arch = "x86"))]
impl Natives {
    fn at(&self, va: usize) -> usize {
        self.base + va - 0x0040_0000
    }
    fn manager(&self) -> bool {
        let at = self.at(PARTY_MANAGER);
        if !crate::win::readable(at, 4) {
            return false;
        }
        // SAFETY: `readable` proved `at..at + 4` is committed and readable.
        unsafe { core::ptr::read_volatile(at as *const u32) != 0 }
    }
    /// The live bytes at `target` are the verified getter's prologue: the
    /// host-reported base is not trusted alone (a test host maps nowhere
    /// near the game, and its own process may hold code at that address).
    fn getter(&self, target: usize, expected: &[u8; 32]) -> bool {
        if !crate::win::LiveMemory.executable(target) || !crate::win::readable(target, 32) {
            return false;
        }
        // SAFETY: `readable` proved `target..target + 32` is committed and readable.
        let live = unsafe { core::slice::from_raw_parts(target as *const u8, 32) };
        live == expected
    }
}

impl Game for Natives {
    fn scenario(&self) -> Option<u32> {
        #[cfg(all(windows, target_arch = "x86"))]
        {
            let target = self.at(0x00b6_7f90);
            if !self.getter(target, &GET_SCRIPT_WORK) || !self.manager() {
                return None;
            }
            // SAFETY: the verified cdecl getter; index 0 is in range.
            let get: extern "C" fn(i32) -> u32 = unsafe { core::mem::transmute(target) };
            Some(get(0))
        }
        #[cfg(not(all(windows, target_arch = "x86")))]
        {
            None
        }
    }

    fn savepoint(&self) -> Option<SavePoint> {
        #[cfg(all(windows, target_arch = "x86"))]
        {
            let target = self.at(0x00b6_9af0);
            if !self.getter(target, &GET_SAVEPOINT) || !self.manager() {
                return None;
            }
            let mut out = [0u8; 16];
            // SAFETY: the verified cdecl getter writes 16 bytes to `out`.
            let get: extern "C" fn(*mut u8) = unsafe { core::mem::transmute(target) };
            get(out.as_mut_ptr());
            Some(out)
        }
        #[cfg(not(all(windows, target_arch = "x86")))]
        {
            None
        }
    }
}

/// Verify the getters of the host's game in `code` (logged after `tag`);
/// `None` when the game has none or the bytes differ.
pub fn natives(host: &Host, tag: Tag, code: &dyn Code, memory: &dyn Memory) -> Option<Natives> {
    let Some(table) = sites(host.game()) else {
        host.warn(format_args!(
            "{tag}: progress: not available for game {}",
            host.game()
        ));
        return None;
    };
    verify_logged(host, tag, "progress", table, code, memory).then_some(Natives {
        base: host.image().base,
    })
}

#[cfg(test)]
#[path = "progress_tests.rs"]
mod tests;
