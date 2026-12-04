//! Shared hook points: one owner per game function, any number of units
//! behind it.
//!
//! The host's MinHook takes one hook per target, and a unit's `hook` site
//! refuses another component's detour ([`mod@crate::sites`]). So two units
//! that both need the same game function cannot each hook it. The hub
//! solves that once for every such function, a **point**:
//!
//! * **one section per process.** The points and their subscribers live
//!   in the shared section `Local\crystalworkshop-ext-sdk.hub.<LAYOUT>.<game>.<pid>`
//!   ([`crate::shared`]), with the same version and size guard as the menu
//!   registry: a unit built with another [`LAYOUT`] maps another section,
//!   and a section of another size, layout or game is refused.
//! * **the first unit owns the hook.** [`Unit::claim`] reads the point's
//!   entry. Retail bytes and no live owner: this unit installs
//!   ([`Role::Install`]) the SDK's detour for the point with its own
//!   MinHook set, then records itself with [`Claim::commit`] (module,
//!   detour, trampoline). A later unit finds exactly the owner's `jmp`
//!   there and only registers ([`Role::Chained`]). Anything else at the
//!   entry (another build, a foreign detour, an owner of another layout
//!   whose section this unit cannot see) fails closed and nothing is
//!   stacked.
//! * **subscribers in registration order.** Every unit registers its
//!   handlers with [`Unit::subscribe`]: a C-ABI dispatch function of its
//!   own SDK copy plus a value handed back to it, for one key (or key 0:
//!   every call). The owner's detour copies the matching records under the
//!   lock, releases it, then offers the call to each in registration order
//!   ([`Unit::offer`]). **The first subscriber that answers ends the
//!   chain; when nobody answers, the original game code runs.** An
//!   exclusive key (a gateway channel) has at most one subscriber.
//! * **lifetime.** Claiming pins the unit's DLL for the process (as the
//!   menu does), so no record ever points at unloaded code. On shutdown a
//!   unit calls [`Unit::release`]: its subscribers go, and a point it owns
//!   is marked unowned; the owner then removes its hook (the host does it
//!   anyway after a failed init). The next unit that claims the point finds
//!   retail bytes again and installs; the survivors' records stay. Until
//!   then the point runs the game's own code.
//! * **a stale owner.** An owner whose hook is gone (its init failed after
//!   the commit and the host removed the hook) leaves retail bytes behind;
//!   the next claimer replaces it ([`Claim::replaced`]).
//!
//! # Points
//!
//! | Point | Name | Game function | Status |
//! | --- | --- | --- | --- |
//! | [`points::GATEWAY`] | `party.call_native` | XIII `Party_CallNative` `00b25b60` | [`crate::gateway`] |
//! | [`points::UI_WINDOW_OPEN`] | `ui.window_open` | XIII `GuiManager_CreateNamedMessageWindow` `008ef490` (thiscall, `RET 0x30`) | [`crate::ui`] |
//! | [`points::UI_MISSION_TITLE`] | `ui.mission_title` | XIII `GuiManager_CreateMissionTitle` `008ec1a0` (thiscall, `RET 0x10`) | [`crate::ui`] |
//! | [`points::UI_SUBLOCATION_TITLE`] | `ui.sublocation_title` | XIII `GuiManager_CreateSubLocationTitle` `008ef800` (thiscall, `RET 0x10`) | [`crate::ui`] |
//! | [`points::UI_TEXT_ASSIGN`] | `ui.text_assign` | XIII `GuiResourceString::Assign` `008fc870` (thiscall, `RET 8`) | [`crate::ui`] |
//!
//! A new point gets an ID and a name here and its verified site and detour
//! in the module that ships it; the Datalog support adds its own points the
//! same way (and serves Datalog text through `ui.text_assign`). Each point
//! defines the record its subscribers receive (`args`); changing one bumps
//! [`LAYOUT`].
use crate::hooks::HookFailure;
use crate::image::{Code, Image};
use crate::shared::{Guard, SectionError, Shared};
use crate::sites::{self, Memory, Problem, Site};
use core::ffi::c_void;
use core::fmt;

/// `"WSHB"`: the section header's magic.
pub const MAGIC: u32 = u32::from_le_bytes(*b"WSHB");
/// The table layout (part of the section name).
pub const LAYOUT: u32 = 1;
/// Point records in the table.
pub const POINTS: usize = 16;
/// Subscriber records in the table (all points together).
pub const SUBSCRIBERS: usize = 64;
/// Subscriber flag: the key belongs to this subscriber alone.
pub const EXCLUSIVE: u32 = 1;

/// A four-character code as a big-endian `u32` (`b"TUNE"` → `0x54554e45`,
/// the value a script writes as `0x54554E45`).
pub const fn fourcc(name: [u8; 4]) -> u32 {
    u32::from_be_bytes(name)
}

/// Point IDs.
pub mod points {
    use super::fourcc;
    /// `party.call_native`: the script → unit gateway ([`crate::gateway`]).
    pub const GATEWAY: u32 = fourcc(*b"GATE");
    /// `ui.window_open`: a message window opens ([`crate::ui::on_window`]).
    pub const UI_WINDOW_OPEN: u32 = fourcc(*b"UIWO");
    /// `ui.mission_title`: the mission title shows ([`crate::ui::on_banner`]).
    pub const UI_MISSION_TITLE: u32 = fourcc(*b"UIMT");
    /// `ui.sublocation_title`: the title card shows ([`crate::ui::on_banner`]).
    pub const UI_SUBLOCATION_TITLE: u32 = fourcc(*b"UISL");
    /// `ui.text_assign`: a GUI text is assigned ([`crate::ui::serve_texts`]).
    pub const UI_TEXT_ASSIGN: u32 = fourcc(*b"UITA");
    /// Every named point.
    pub const NAMED: [(u32, &str); 5] = [
        (GATEWAY, "party.call_native"),
        (UI_WINDOW_OPEN, "ui.window_open"),
        (UI_MISSION_TITLE, "ui.mission_title"),
        (UI_SUBLOCATION_TITLE, "ui.sublocation_title"),
        (UI_TEXT_ASSIGN, "ui.text_assign"),
    ];

    /// The name of point `id`.
    pub fn name(id: u32) -> Option<&'static str> {
        NAMED.iter().find(|p| p.0 == id).map(|p| p.1)
    }
}

/// A point of one game build: its ID and the verified entry it hooks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Point {
    /// The point ID ([`points`]).
    pub id: u32,
    /// The hooked entry (kind `hook`; its retail bytes).
    pub site: Site,
}

/// A point's owner.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PointRecord {
    /// The point ID; 0 = a free record.
    pub id: u32,
    /// Reserved (0).
    pub flags: u32,
    /// The hooked entry (absolute).
    pub target: usize,
    /// The owning unit (its module base); 0 = no owner.
    pub owner: usize,
    /// The owner's detour (the `jmp` destination at the entry).
    pub detour: usize,
    /// The owner's trampoline (the original code).
    pub trampoline: usize,
}

/// One registered handler.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Subscriber {
    /// Its point; 0 = a free record.
    pub point: u32,
    /// Its key; 0 = every call of the point.
    pub key: u32,
    /// Registration order (ascending over the section's life).
    pub order: u32,
    /// [`EXCLUSIVE`] or 0.
    pub flags: u32,
    /// The registering unit (its module base).
    pub module: usize,
    /// The unit's [`DispatchFn`].
    pub dispatch: usize,
    /// The unit's value, handed back to `dispatch`.
    pub user: usize,
}

/// The section's contents.
#[repr(C)]
pub struct Table {
    /// Magic [`MAGIC`], [`LAYOUT`], size and game.
    pub header: crate::shared::Header,
    /// The next registration order.
    pub next_order: u32,
    /// Reserved (0).
    pub reserved: u32,
    /// The point owners.
    pub points: [PointRecord; POINTS],
    /// The handlers.
    pub subscribers: [Subscriber; SUBSCRIBERS],
}

/// The hub section: the lock and the [`Table`].
pub type Hub = Shared<Table>;

impl Shared<Table> {
    /// An empty, unlocked hub (what a fresh section holds: all zero).
    pub const fn new() -> Hub {
        // SAFETY: every field is an integer or an array of integers.
        unsafe { Shared::zeroed() }
    }
}

impl Default for Hub {
    fn default() -> Self {
        Self::new()
    }
}

/// A subscriber's entry, in the registering unit's own SDK copy:
/// `args` is the point's record, `user` the subscriber's value; it writes
/// `*answer` and returns 1 when it answers, 0 to pass the call on. It
/// must never unwind.
pub type DispatchFn =
    unsafe extern "C" fn(args: *const c_void, user: usize, answer: *mut i32) -> i32;

/// Why the hub refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HubError {
    /// The shared section is unusable.
    Section(SectionError),
    /// The point has no verified site for this game.
    Unsupported {
        /// The point.
        point: u32,
        /// The game.
        game: u32,
    },
    /// The point's entry is not retail and not the owner's detour.
    Site {
        /// The site.
        name: &'static str,
        /// Its RVA.
        rva: u32,
        /// What was found.
        problem: Problem,
    },
    /// The unit could not be pinned.
    Pin,
    /// No free point or subscriber record.
    Full,
    /// The key is held by another subscriber.
    Taken {
        /// The point.
        point: u32,
        /// The key.
        key: u32,
    },
    /// The key cannot be used.
    Key(u32),
    /// The point has no owner yet: claim and commit first.
    NotInstalled(u32),
    /// Another unit owns the point.
    Owned {
        /// The point.
        point: u32,
        /// The owner's module base.
        owner: usize,
    },
    /// The owner's hook could not be installed.
    Hook(HookFailure),
    /// A commit without a trampoline.
    Trampoline,
}

impl From<SectionError> for HubError {
    fn from(e: SectionError) -> Self {
        HubError::Section(e)
    }
}

/// `'TUNE'` for a printable four-character key, else its hex value.
pub(crate) struct KeyText(pub u32);

impl fmt::Display for KeyText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let b = self.0.to_be_bytes();
        if b.iter().all(|c| (0x21..=0x7e).contains(c)) {
            write!(f, "'{}'", core::str::from_utf8(&b).unwrap_or("?"))
        } else {
            write!(f, "{:#010x}", self.0)
        }
    }
}

struct PointText(u32);

impl fmt::Display for PointText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match points::name(self.0) {
            Some(name) => f.write_str(name),
            None => write!(f, "point {:#010x}", self.0),
        }
    }
}

impl fmt::Display for HubError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            HubError::Section(e) => write!(f, "hub: {e}"),
            HubError::Unsupported { point, game } => {
                write!(f, "{} is not available for game {game}", PointText(point))
            }
            HubError::Site { name, rva, problem } => {
                write!(f, "{name} @ rva {rva:#010x}: {problem}")
            }
            HubError::Pin => f.write_str("the unit could not be pinned"),
            HubError::Full => f.write_str("the shared hub is full"),
            HubError::Taken { point, key } => {
                write!(f, "{} of {} is taken", KeyText(key), PointText(point))
            }
            HubError::Key(key) => write!(f, "{} is not a valid key", KeyText(key)),
            HubError::NotInstalled(point) => write!(f, "{} is not installed", PointText(point)),
            HubError::Owned { point, owner } => write!(
                f,
                "{} is already owned by the unit at {owner:#010x}",
                PointText(point)
            ),
            HubError::Hook(e) => write!(f, "{e}"),
            HubError::Trampoline => f.write_str("commit with no trampoline"),
        }
    }
}

/// What a claiming unit must do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// Install the point's detour, then [`Claim::commit`].
    Install,
    /// Another unit owns the point: only subscribe.
    Chained,
    /// This unit already owns it: only subscribe.
    Owned,
}

/// What [`Unit::release`] removed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Released {
    /// Points this unit owned (now unowned).
    pub points: usize,
    /// Subscriber records.
    pub subscribers: usize,
}

/// One unit's view of the hub: the shared table and the unit's identity.
#[derive(Clone, Copy)]
pub struct Unit {
    table: &'static Hub,
    module: usize,
    game: u32,
    pin: fn() -> bool,
}

impl fmt::Debug for Unit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Unit")
            .field("module", &self.module)
            .field("game", &self.game)
            .finish_non_exhaustive()
    }
}

/// A claimed point: see [`Unit::claim`].
#[derive(Clone, Copy, Debug)]
pub struct Claim {
    unit: Unit,
    point: Point,
    target: usize,
    role: Role,
    replaced: usize,
}

impl Unit {
    /// This unit in the running process: the mapped section of `game`
    /// (32-bit Windows), pinned and identified by its module. Elsewhere
    /// (host tests) each thread is one process with its own table, so
    /// the in-memory fakes of [`crate::testing`] apply.
    pub fn live(game: u32) -> Result<Unit, HubError> {
        #[cfg(all(windows, target_arch = "x86"))]
        {
            native::live(game)
        }
        #[cfg(not(all(windows, target_arch = "x86")))]
        {
            thread_local! {
                static TABLE: &'static Hub = Box::leak(Box::new(Hub::new()));
            }
            fn pinned() -> bool {
                true
            }
            Ok(Unit::new(TABLE.with(|t| *t), 1, game, pinned))
        }
    }

    /// A unit over an explicit `table`, identified by `module` and pinned
    /// by `pin` (tests, or several fake units in one process).
    pub const fn new(table: &'static Hub, module: usize, game: u32, pin: fn() -> bool) -> Unit {
        Unit {
            table,
            module,
            game,
            pin,
        }
    }

    /// The shared table (to build another unit's view over it in tests).
    pub const fn table(&self) -> &'static Hub {
        self.table
    }

    /// The unit's module base.
    pub const fn module(&self) -> usize {
        self.module
    }

    /// The game.
    pub const fn game(&self) -> u32 {
        self.game
    }

    fn lock(&self) -> Result<Guard<'_, Table>, HubError> {
        let mut t = self.table.lock();
        t.header
            .prepare(MAGIC, LAYOUT, size_of::<Hub>() as u32, self.game)?;
        Ok(t)
    }

    /// Check `point`'s entry in `code` and decide this unit's [`Role`];
    /// pins the unit. Nothing is written: an installing unit hooks the
    /// [`Claim::target`] itself, then calls [`Claim::commit`].
    pub fn claim(
        &self,
        point: &Point,
        image: Image,
        code: &dyn Code,
        memory: &dyn Memory,
    ) -> Result<Claim, HubError> {
        let site = &point.site;
        let len = site.bytes.len();
        let mut found = [0u8; sites::MAX_SITE_BYTES];
        let found = &mut found[..len];
        let error = |problem| HubError::Site {
            name: site.name,
            rva: site.rva,
            problem,
        };
        if !image.contains(site.rva, len) || !code.read(site.rva, found) {
            return Err(error(Problem::OutsideImage));
        }
        let target = image.address(site.rva);
        let record = find(&*self.lock()?, point.id).copied().unwrap_or_default();
        let (role, replaced) = if found == site.bytes {
            (Role::Install, record.owner)
        } else if record.owner != 0 && jumps_to(target, found, site.bytes, record.detour) {
            if record.owner == self.module {
                (Role::Owned, 0)
            } else {
                (Role::Chained, 0)
            }
        } else {
            let read = |rva: u32, out: &mut [u8]| code.read(rva, out);
            let problem = sites::check(site, image, &read, memory)
                .err()
                .unwrap_or(Problem::Bytes);
            return Err(error(problem));
        };
        if role != Role::Owned && !(self.pin)() {
            return Err(HubError::Pin);
        }
        Ok(Claim {
            unit: *self,
            point: *point,
            target,
            role,
            replaced,
        })
    }

    /// Register `dispatch`/`user` for `point` calls with `key` (0: every
    /// call); `exclusive` keeps the key to this subscriber alone. The point
    /// must have an owner. Pins the unit.
    pub fn subscribe(
        &self,
        point: u32,
        key: u32,
        exclusive: bool,
        dispatch: DispatchFn,
        user: usize,
    ) -> Result<(), HubError> {
        if exclusive && key == 0 {
            return Err(HubError::Key(0));
        }
        let mut t = self.lock()?;
        if find(&t, point).is_none_or(|r| r.owner == 0) {
            return Err(HubError::NotInstalled(point));
        }
        let clash = t.subscribers.iter().any(|s| {
            s.point == point && s.key == key && key != 0 && (exclusive || s.flags & EXCLUSIVE != 0)
        });
        if clash {
            return Err(HubError::Taken { point, key });
        }
        let order = t.next_order;
        let Some(free) = t.subscribers.iter_mut().find(|s| s.point == 0) else {
            return Err(HubError::Full);
        };
        if !(self.pin)() {
            return Err(HubError::Pin);
        }
        *free = Subscriber {
            point,
            key,
            order,
            flags: if exclusive { EXCLUSIVE } else { 0 },
            module: self.module,
            dispatch: dispatch as usize,
            user,
        };
        t.next_order = order.wrapping_add(1);
        Ok(())
    }

    /// Remove this unit's subscribers of `point` with `key`; how many.
    pub fn unsubscribe(&self, point: u32, key: u32) -> usize {
        let Ok(mut t) = self.lock() else {
            return 0;
        };
        let mut n = 0;
        for s in t.subscribers.iter_mut() {
            if s.point == point && s.key == key && s.module == self.module {
                *s = Subscriber::default();
                n += 1;
            }
        }
        n
    }

    /// Shutdown: remove every subscriber of this unit and give up every
    /// point it owns (the owner then removes its hook).
    pub fn release(&self) -> Released {
        let Ok(mut t) = self.lock() else {
            return Released::default();
        };
        let mut out = Released::default();
        for s in t.subscribers.iter_mut() {
            if s.point != 0 && s.module == self.module {
                *s = Subscriber::default();
                out.subscribers += 1;
            }
        }
        for p in t.points.iter_mut() {
            if p.id != 0 && p.owner == self.module {
                p.owner = 0;
                p.detour = 0;
                p.trampoline = 0;
                out.points += 1;
            }
        }
        out
    }

    /// The owner's detour body: offer `args` to the subscribers of `point`
    /// for `key` (and the catch-all ones), in registration order; the first
    /// answer, or `None` (run the original).
    ///
    /// # Safety
    /// `args` is the point's record (as its subscribers expect it), valid
    /// for the whole call.
    pub unsafe fn offer(&self, point: u32, key: u32, args: *const c_void) -> Option<i32> {
        let mut chain = [(0u32, 0usize, 0usize); SUBSCRIBERS];
        let mut n = 0;
        {
            let t = self.lock().ok()?;
            for s in t.subscribers.iter() {
                if s.point == point && (s.key == 0 || s.key == key) {
                    chain[n] = (s.order, s.dispatch, s.user);
                    n += 1;
                }
            }
        }
        let chain = &mut chain[..n];
        chain.sort_unstable_by_key(|c| c.0);
        chain.iter().find_map(|&(_, dispatch, user)| {
            let mut answer = 0i32;
            // SAFETY: `dispatch` is a pinned unit's `DispatchFn` (records
            // are written only by `subscribe`).
            let f = unsafe { core::mem::transmute::<usize, DispatchFn>(dispatch) };
            // SAFETY: caller contract: the point's record, valid for the call.
            (unsafe { f(args, user, &mut answer) } != 0).then_some(answer)
        })
    }

    /// The owner's trampoline of `point` (0: no owner).
    pub fn trampoline(&self, point: u32) -> usize {
        self.lock()
            .ok()
            .and_then(|t| find(&t, point).map(|r| r.trampoline))
            .unwrap_or(0)
    }

    /// A copy of `point`'s record.
    pub fn record(&self, point: u32) -> Result<Option<PointRecord>, HubError> {
        Ok(find(&*self.lock()?, point).copied())
    }

    /// Copies of `point`'s subscribers, in registration order.
    pub fn subscribers(&self, point: u32) -> Result<Vec<Subscriber>, HubError> {
        let t = self.lock()?;
        let mut out: Vec<Subscriber> = t
            .subscribers
            .iter()
            .filter(|s| s.point == point)
            .copied()
            .collect();
        out.sort_unstable_by_key(|s| s.order);
        Ok(out)
    }
}

fn find(t: &Table, point: u32) -> Option<&PointRecord> {
    t.points.iter().find(|p| p.id == point && point != 0)
}

/// Whether `found` (at absolute `at`) is `jmp detour` over the retail
/// `expected` (every byte past the jump still retail).
fn jumps_to(at: usize, found: &[u8], expected: &[u8], detour: usize) -> bool {
    if found.len() <= 5 || found[0] != 0xe9 || found[5..] != expected[5..] {
        return false;
    }
    let rel = u32::from_le_bytes([found[1], found[2], found[3], found[4]]);
    detour != 0 && (at as u32).wrapping_add(5).wrapping_add(rel) as usize == detour
}

impl Claim {
    /// What this unit must do.
    pub const fn role(&self) -> Role {
        self.role
    }

    /// The point's entry (absolute): the hook target.
    pub const fn target(&self) -> usize {
        self.target
    }

    /// The stale owner an install replaces (0: none).
    pub const fn replaced(&self) -> usize {
        self.replaced
    }

    /// After installing `detour` at [`Claim::target`]: record this unit as
    /// the owner, with the hook's `trampoline`. Refused when someone else
    /// committed since the claim, or for a claim that installs nothing.
    pub fn commit(&self, detour: usize, trampoline: usize) -> Result<(), HubError> {
        let point = self.point.id;
        let mut t = self.unit.lock()?;
        let current = find(&t, point).map_or(0, |r| r.owner);
        if self.role != Role::Install || (current != 0 && current != self.replaced) {
            return Err(HubError::Owned {
                point,
                owner: current,
            });
        }
        if trampoline == 0 {
            return Err(HubError::Trampoline);
        }
        let index = match t.points.iter().position(|p| p.id == point) {
            Some(i) => i,
            None => t
                .points
                .iter()
                .position(|p| p.id == 0)
                .ok_or(HubError::Full)?,
        };
        t.points[index] = PointRecord {
            id: point,
            flags: 0,
            target: self.target,
            owner: self.unit.module,
            detour,
            trampoline,
        };
        Ok(())
    }
}

/// Publish `fresh` into `slot` unless another thread already did. Returns
/// the pointer every caller must use; `discard` receives `fresh` when it
/// lost the race.
#[cfg_attr(
    not(any(test, all(windows, target_arch = "x86"))),
    allow(dead_code, reason = "used by the live process")
)]
pub(crate) fn publish_once<T>(
    slot: &core::sync::atomic::AtomicPtr<T>,
    fresh: *mut T,
    discard: impl FnOnce(*mut T),
) -> *mut T {
    use core::sync::atomic::Ordering;
    match slot.compare_exchange(
        core::ptr::null_mut(),
        fresh,
        Ordering::AcqRel,
        Ordering::Acquire,
    ) {
        Ok(_) => fresh,
        Err(winner) => {
            discard(fresh);
            winner
        }
    }
}

#[cfg(all(windows, target_arch = "x86"))]
#[path = "hub_native.rs"]
pub(crate) mod native;

#[cfg(test)]
#[path = "hub_tests.rs"]
mod tests;
