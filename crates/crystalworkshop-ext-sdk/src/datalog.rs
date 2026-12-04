//! Mod entries in FINAL FANTASY XIII's Datalog.
//!
//! A unit declares a [`Book`] of [`Entry`]s. Each entry is an ordinary
//! `auto_clip` record the mod ships as data (its title, picture and body
//! keys `$…p0`, `$…p1`, …), shown by the retail Datalog as if it were a
//! retail one: the category row, the NEW badges (pause menu, category,
//! entry), the "Datalog updated" notice and the body pages. One entry can
//! gain a page per unlock: the Datalog shows only the unlocked pages, in
//! key order.
//!
//! **The save is never written.** An entry's state (its unlocked pages and
//! whether it was read) lives in the process's shared Datalog section and,
//! per save slot, in the unit's host storage region
//! `<unit>.datalog.per_save` ([`crate::per_save`]); loading a slot restores
//! that slot's state and a new game clears it. Without the unit (or the
//! SDK), the game finds no state for the entry and shows the retail
//! Datalog.
//!
//! ```no_run
//! use crystalworkshop_ext_sdk::datalog::{Book, Category, Entry};
//! use crystalworkshop_ext_sdk::log::Tag;
//! use crystalworkshop_ext_sdk::per_save::Opening;
//! use crystalworkshop_ext_sdk::unit::{Init, InitResult};
//!
//! static ENTRIES: [Entry; 1] = [Entry {
//!     record: "atc_1050",
//!     category: Category::Retail(5),
//!     clip: 14,
//!     pages: 5,
//! }];
//! static LORE: Book = Book::new("example.crucible", &ENTRIES);
//! const TAG: Tag = Tag::new("crucible", "1.6.0");
//!
//! fn on_save(event: &crystalworkshop_ext_sdk::abi::SaveEvent) -> i32 {
//!     LORE.on_event(event)
//! }
//! fn log(level: u32, line: &str) { let _ = (level, line); }
//!
//! fn start(init: &Init) -> InitResult {
//!     let opening = Opening {
//!         tag: TAG, log, on_save, default_slots: 100,
//!         subject: "the Datalog entries", plural: true,
//!     };
//!     if let Err(why) = LORE.open_in(init, &opening) {
//!         init.host().warn(format_args!("{TAG}: no Datalog entries: {why}"));
//!     }
//!     Ok(())
//! }
//! ```
//!
//! # Unlocking pages
//!
//! * **From a script**, with the retail natives and a page name:
//!   `White.setAutoClipOpenFlagById("atc_1050#2", true)` unlocks page 2
//!   (`#1` … `#10`), `false` locks it, and
//!   `getAutoClipOpenFlagById("atc_1050#2")` tests it. The game posts the
//!   "Datalog updated" notice itself when a page is new. Without the unit
//!   the game finds no record named `atc_1050#2`: it answers 0 and writes
//!   nothing. **Never** use the plain forms (`"atc_1050"`, or
//!   `setAutoClipOpenFlag(5, 14, …)`) for a mod entry: without the unit
//!   they would write the save. (With the unit they open page 1 or close
//!   every page, never the save.)
//! * **From native code**: [`Book::unlock`], [`Book::lock`] and
//!   [`Book::close`], on the game thread. A new page posts the notice when
//!   the game's Datalog command is unlocked, as the natives do.
//!
//! A new page clears "read", so the entry shows NEW again.
//!
//! # Rules
//!
//! Your book can register up to 32 entries, the number that fits in a save slot.
//! An entry is refused (and logged) for category 7 (chapters) or 14 (Enemy
//! Intel), a clip index of 64 or more or one the game uses in that category
//! ([`registry::RETAIL_MAX`]; so a category's list never passes 64), a
//! `(category, clip)` or record another entry holds, a record name over 13
//! bytes, or more than 10 pages. A unit can own one of the three categories retail never
//! shows, 8, 9 and 15 ([`Category::Own`]): **the first unit to claim one
//! keeps it** and ships its `$m_atcl_catNN` / `$m_atcl_catNNh` texts (15
//! has none in retail; 8 and 9 are empty); a second claim is refused. At
//! the first Datalog opening every entry is checked against the game's
//! record of its name; a missing record or other category bits turns the
//! entry off (the game's own answers apply).
//!
//! # How it works
//!
//! The Datalog reads the save's open and read masks directly in several
//! places, so the SDK redirects 17 calls and changes 4 operands in the
//! game's code ([`profiles`]), each verified byte for byte first. The first
//! unit that opens a book writes them and pins itself; every later unit
//! accepts exactly the owner's patches (anything else fails closed) and
//! only registers its entries. A redirect answers a registered entry from
//! the shared section and passes everything else to the game's code with
//! its own arguments ([`registry`]). The patches stay for the life of the
//! process (the owner is pinned); a unit that shuts down removes its
//! entries ([`Book::shutdown`]).
//!
//! XIII-2 and LIGHTNING RETURNS: their Datalogs are other systems;
//! [`profiles::profile`] has named slots for them and [`Book::open_in`]
//! answers [`DatalogError::Unsupported`].
use crate::abi::SaveEvent;
use crate::host::Host;
use crate::image::Image;
use crate::per_save::{self, Adapter, Body, Opening, PerSave};
use crate::shared::SectionError;
use crate::sites::{self, Memory, Problem};
use crate::unit::Init;
use core::fmt;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{Mutex, OnceLock};

#[path = "datalog_profiles.rs"]
pub mod profiles;
#[path = "datalog_registry.rs"]
pub mod registry;

#[cfg(all(windows, target_arch = "x86"))]
#[path = "datalog_native.rs"]
mod native;

use crate::menu::profiles::call_bytes;
use profiles::{BytePatch, Profile, call};
use registry::{Refusal, Section, Table};

/// The tag of the Datalog's log lines.
pub const TAG: &str = "crystalworkshop-ext-sdk datalog";

/// An entry's category.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Category {
    /// A retail category shared by clip index: 0..=6 or 10..=13.
    Retail(u8),
    /// A category retail never shows, owned by this unit: 8, 9 or 15.
    Own(u8),
}

impl Category {
    /// The category number.
    pub const fn number(self) -> u8 {
        match self {
            Category::Retail(c) | Category::Own(c) => c,
        }
    }
}

/// One Datalog entry: the `auto_clip` record the mod ships.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry {
    /// The record name (its WDB id), 1..=13 printable bytes, no `#`.
    pub record: &'static str,
    /// The record's category (its `+0x14` bits 0..3).
    pub category: Category,
    /// The record's clip index (bits 4..10), below 64.
    pub clip: u8,
    /// Its body pages (keys `…p0` … `…p9`), 1..=10.
    pub pages: u8,
}

/// Whether a call changed anything.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    /// The state changed.
    Changed,
    /// It was already so.
    Unchanged,
}

/// What [`Book::open_in`] did with the patches.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// This unit wrote the patches and owns them.
    Owner,
    /// Another unit owns them; this one only registered.
    Adopted,
}

/// What [`Book::open_in`] registered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Opened {
    /// Who owns the patches.
    pub role: Role,
    /// Entries registered.
    pub entries: usize,
    /// Entries refused, with why.
    pub refused: Vec<(&'static str, Refusal)>,
}

/// Why the Datalog refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DatalogError {
    /// Not inside the game (a host build without [`crate::testing::FakeDatalog`]).
    NotNative,
    /// No Datalog profile for this game.
    Unsupported(u32),
    /// A verified site does not match (another build, or another mod's
    /// patch).
    Site {
        /// The site.
        name: &'static str,
        /// Its RVA.
        rva: u32,
        /// What was found.
        problem: Problem,
    },
    /// The shared section is unusable.
    Section(SectionError),
    /// The unit could not be pinned.
    Pin,
    /// Writing a patch failed (everything written was restored).
    Patch {
        /// The site.
        name: &'static str,
        /// Its RVA.
        rva: u32,
    },
    /// [`Book::open_in`] has not run (or failed).
    NotOpen,
    /// [`Book::open_in`] already ran for this book.
    AlreadyOpen,
    /// The book has no registered entry with this record.
    Unknown,
    /// The entry was turned off at the first Datalog opening.
    Off,
    /// No such page.
    Page(u8),
}

impl From<SectionError> for DatalogError {
    fn from(e: SectionError) -> Self {
        DatalogError::Section(e)
    }
}

impl fmt::Display for DatalogError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DatalogError::NotNative => f.write_str("not running inside the game"),
            DatalogError::Unsupported(g) => write!(f, "game {g} has no Datalog support yet"),
            DatalogError::Site { name, rva, problem } => {
                write!(f, "{name} @ RVA {rva:#x}: {problem}")
            }
            DatalogError::Section(e) => write!(f, "datalog: {e}"),
            DatalogError::Pin => f.write_str("the unit could not be pinned"),
            DatalogError::Patch { name, rva } => {
                write!(f, "{name} @ RVA {rva:#x}: patch write failed")
            }
            DatalogError::NotOpen => f.write_str("the Datalog book is not open"),
            DatalogError::AlreadyOpen => f.write_str("the Datalog book is already open"),
            DatalogError::Unknown => f.write_str("no such entry in this book"),
            DatalogError::Off => f.write_str("the entry is off (its game record did not match)"),
            DatalogError::Page(p) => write!(f, "no page {p}"),
        }
    }
}

// ---- the process: the live game or a fake ---------------------------------

/// The patch owner's view, for its redirects.
#[derive(Clone, Copy)]
#[cfg_attr(not(all(windows, target_arch = "x86")), allow(dead_code))]
pub(crate) struct Owner {
    pub(crate) profile: &'static Profile,
    pub(crate) base: usize,
    pub(crate) table: &'static Section,
    pub(crate) host: Option<Host>,
}

/// The process the Datalog runs in.
pub(crate) trait Process {
    /// Copy main-image bytes at `rva`.
    fn read(&self, image: Image, rva: u32, out: &mut [u8]) -> bool;
    /// Write main-image bytes at `rva`.
    fn write(&self, image: Image, rva: u32, bytes: &[u8]) -> bool;
    /// What the site policy may consult.
    fn memory(&self) -> &dyn Memory;
    /// The shared section of `game`.
    fn section(&self, game: u32) -> Result<&'static Section, SectionError>;
    /// This unit's identity (its module base).
    fn module(&self) -> usize;
    /// This unit's redirects, in [`call`] order.
    fn detours(&self) -> [usize; call::COUNT];
    /// Keep this unit loaded for the process lifetime.
    fn pin(&self) -> bool;
    /// This unit now owns the patches (set before the first write).
    fn adopt(&self, owner: Owner);
    /// Post the "Datalog updated" notice when the game's Datalog command is
    /// unlocked; whether it was posted.
    fn notice(&self, image: Image) -> bool;
}

thread_local! {
    static TEST_PROCESS: RefCell<Option<Rc<dyn Process>>> = const { RefCell::new(None) };
}

/// Install this thread's fake process.
pub(crate) fn set_test_process(process: Rc<dyn Process>) {
    TEST_PROCESS.with(|t| *t.borrow_mut() = Some(process));
}

/// Remove this thread's fake process when it is the one at `process`.
pub(crate) fn clear_test_process(process: *const ()) {
    TEST_PROCESS.with(|t| {
        let mut t = t.borrow_mut();
        if t.as_ref()
            .is_some_and(|p| Rc::as_ptr(p) as *const () == process)
        {
            *t = None;
        }
    });
}

fn with_process<R>(
    f: impl FnOnce(&dyn Process) -> Result<R, DatalogError>,
) -> Result<R, DatalogError> {
    if let Some(p) = TEST_PROCESS.with(|t| t.borrow().clone()) {
        return f(&*p);
    }
    #[cfg(all(windows, target_arch = "x86"))]
    {
        f(&native::Live)
    }
    #[cfg(not(all(windows, target_arch = "x86")))]
    {
        let _ = f;
        Err(DatalogError::NotNative)
    }
}

// ---- the patches ----------------------------------------------------------

/// One patched place: `(rva, the SDK's bytes, the retail bytes)`.
type Bytes = (u32, Vec<u8>, Vec<u8>);

/// Every patch of `profile`, leading to `detours`, the order operand
/// pointing at `order_at`.
pub(crate) fn patches(
    profile: &Profile,
    image: Image,
    detours: &[usize; call::COUNT],
    order_at: usize,
) -> Vec<(&'static str, Bytes)> {
    let mut out: Vec<(&'static str, Bytes)> = profile
        .calls
        .iter()
        .zip(detours)
        .map(|(c, &d)| {
            let new = call_bytes(image.address(c.rva) as u32, d as u32);
            (c.name, (c.rva, new.to_vec(), c.retail().to_vec()))
        })
        .collect();
    let order = profile.order;
    out.push((
        order.name,
        (
            order.rva,
            (order_at as u32).to_le_bytes().to_vec(),
            (image.address(order.target) as u32).to_le_bytes().to_vec(),
        ),
    ));
    out.extend(
        profile
            .bytes
            .iter()
            .map(|b: &BytePatch| (b.name, (b.rva, vec![b.value], vec![b.retail]))),
    );
    out
}

/// Every patch holds its retail bytes, or (`owned`) exactly the owner's.
fn check_patches(
    p: &dyn Process,
    image: Image,
    patches: &[(&'static str, Bytes)],
    owned: bool,
) -> Result<(), DatalogError> {
    for (name, (rva, new, old)) in patches {
        let mut found = vec![0u8; old.len()];
        if !image.contains(*rva, found.len()) || !p.read(image, *rva, &mut found) {
            return Err(site_error(name, *rva, Problem::OutsideImage));
        }
        if found != *(if owned { new } else { old }) {
            return Err(site_error(name, *rva, Problem::Bytes));
        }
    }
    Ok(())
}

/// Write every patch; on a failure restore what was written.
fn write_patches(
    p: &dyn Process,
    image: Image,
    patches: &[(&'static str, Bytes)],
) -> Result<(), DatalogError> {
    for (done, (name, (rva, new, _))) in patches.iter().enumerate() {
        if !p.write(image, *rva, new) {
            for (_, (rva, _, old)) in patches[..done].iter().rev() {
                p.write(image, *rva, old);
            }
            return Err(DatalogError::Patch { name, rva: *rva });
        }
    }
    Ok(())
}

fn site_error(name: &'static str, rva: u32, problem: Problem) -> DatalogError {
    DatalogError::Site { name, rva, problem }
}

/// The build identity, the functions the redirects call and the code they
/// rely on, then the global loads (against the loaded base).
fn verify_build(p: &dyn Process, image: Image, profile: &Profile) -> Result<(), DatalogError> {
    let read = |rva: u32, out: &mut [u8]| p.read(image, rva, out);
    for site in profile.sites {
        sites::check(site, image, &read, p.memory())
            .map_err(|e| site_error(site.name, site.rva, e))?;
    }
    for ptr in profile.pointers {
        let n = ptr.prefix.len() + 4;
        let mut found = vec![0u8; n];
        if !image.contains(ptr.rva, n) || !read(ptr.rva, &mut found) {
            return Err(site_error(ptr.name, ptr.rva, Problem::OutsideImage));
        }
        let address = (image.address(ptr.target) as u32).to_le_bytes();
        if found[..ptr.prefix.len()] != *ptr.prefix || found[ptr.prefix.len()..] != address {
            return Err(site_error(ptr.name, ptr.rva, Problem::Bytes));
        }
    }
    Ok(())
}

/// The first Datalog opening: check every live entry against the game's
/// record of its name ([`Table::resolve`]). The lookups run outside the
/// section lock and each entry turned off is logged after; once per
/// process. How many entries were turned off.
pub(crate) fn resolve_once(
    table: &Section,
    lookup: &registry::Lookup<'_>,
    host: Option<&Host>,
) -> usize {
    let names: Vec<[u8; 16]> = {
        let t = table.lock();
        if t.flags & registry::RESOLVED != 0 {
            return 0;
        }
        t.records
            .iter()
            .filter(|r| r.live())
            .map(|r| r.name)
            .collect()
    };
    let found: Vec<([u8; 16], registry::Found)> =
        names.into_iter().map(|n| (n, lookup(&n))).collect();
    let known = |name: &[u8; 16]| found.iter().find(|f| f.0 == *name).and_then(|f| f.1);
    let mut off = Vec::new();
    table.lock().resolve(&known, &mut |r, f| off.push((*r, f)));
    for (r, f) in &off {
        let name = String::from_utf8_lossy(r.name());
        let why = match f {
            None => "the game has no such record".to_string(),
            Some((c, i)) => format!(
                "the game's record is category {c}, clip {i}, not {}, {}",
                r.category, r.clip
            ),
        };
        if let Some(host) = host {
            host.warn(format_args!("{TAG}: entry {name} is off: {why}"));
        }
    }
    off.len()
}

// ---- the book -------------------------------------------------------------

/// Per-save payload: 32 slots of `{fnv1a(record) u32, pages u16, flags u8, 0}`.
pub const SLOTS: usize = 32;
/// Bytes of one slot.
pub const SLOT_BYTES: usize = 8;
/// The per-save record version.
pub const VERSION: u8 = 1;
/// Slot flag: the entry was read.
pub const SLOT_READ: u8 = 1;

/// The fixed per-save layout hash (independent of the entries).
pub fn layout_hash() -> u32 {
    per_save::fnv1a(
        b"crystalworkshop-ext-sdk.datalog/1: 32 x {fnv1a(record) u32, pages u16, flags u8, 0}",
    )
}

#[derive(Clone, Copy)]
struct Bound {
    table: &'static Section,
    module: usize,
    image: Image,
}

/// One unit's Datalog entries; usable in a `static`.
pub struct Book {
    unit: &'static str,
    entries: &'static [Entry],
    bound: OnceLock<Bound>,
    store: OnceLock<PerSave>,
    carry: Mutex<Vec<[u8; SLOT_BYTES]>>,
}

impl fmt::Debug for Book {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Book")
            .field("unit", &self.unit)
            .field("entries", &self.entries.len())
            .finish_non_exhaustive()
    }
}

impl Book {
    /// The book of `unit` (its per-save region is `<unit>.datalog.per_save`).
    pub const fn new(unit: &'static str, entries: &'static [Entry]) -> Book {
        Book {
            unit,
            entries,
            bound: OnceLock::new(),
            store: OnceLock::new(),
            carry: Mutex::new(Vec::new()),
        }
    }

    /// The unit ID.
    pub const fn unit(&self) -> &'static str {
        self.unit
    }

    /// The entries.
    pub const fn entries(&self) -> &'static [Entry] {
        self.entries
    }

    /// The per-save store (after [`Book::open_in`]).
    pub fn store(&self) -> Option<&PerSave> {
        self.store.get()
    }

    /// The `init` step: verify the build, write the shared patches when no
    /// unit has yet (else accept exactly the owner's), pin the unit,
    /// register the entries (each refusal logged), then open the per-save
    /// store `<unit>.datalog.per_save` with `o` (whose `on_save` must call
    /// [`Book::on_event`]). Only once per book.
    pub fn open_in(&'static self, init: &Init, o: &Opening) -> Result<Opened, DatalogError> {
        let host = init.host();
        let result = with_process(|p| self.open_with(p, host));
        match &result {
            Ok(opened) => {
                let store = self.store.get_or_init(|| {
                    let id: &'static str =
                        Box::leak(format!("{}.datalog", self.unit).into_boxed_str());
                    PerSave::new(id, self)
                });
                let events = store.open_in(init, o);
                let role = match opened.role {
                    Role::Owner => "patched (owner)",
                    Role::Adopted => "joined the owner's patches",
                };
                host.info(format_args!(
                    "{TAG}: {}: {role}, {} entries, {} refused; state per save slot ({events})",
                    self.unit,
                    opened.entries,
                    opened.refused.len()
                ));
                for (record, why) in &opened.refused {
                    host.warn(format_args!(
                        "{TAG}: {}: entry {record} refused: {why}",
                        self.unit
                    ));
                }
            }
            Err(why) => host.warn(format_args!(
                "{TAG}: {}: not installed ({why}); the Datalog stays retail",
                self.unit
            )),
        }
        result
    }

    fn open_with(&'static self, p: &dyn Process, host: &Host) -> Result<Opened, DatalogError> {
        if self.bound.get().is_some() {
            return Err(DatalogError::AlreadyOpen);
        }
        let game = host.game();
        let profile = profiles::profile(game).ok_or(DatalogError::Unsupported(game))?;
        let image = host.image();
        verify_build(p, image, profile)?;
        let section = p.section(game)?;
        let module = p.module();
        let mut t = section.lock();
        t.header.prepare(
            registry::MAGIC,
            registry::LAYOUT,
            size_of::<Section>() as u32,
            game,
        )?;
        let role = if t.owner == 0 {
            let detours = p.detours();
            if detours.contains(&0) {
                return Err(DatalogError::Unsupported(game));
            }
            let order_at = core::ptr::addr_of!(t.order) as usize;
            let list = patches(profile, image, &detours, order_at);
            check_patches(p, image, &list, false)?;
            if !p.pin() {
                return Err(DatalogError::Pin);
            }
            t.order = registry::ORDER;
            // The redirects read the owner state, so it is in place first.
            p.adopt(Owner {
                profile,
                base: image.base,
                table: section,
                host: Some(*host),
            });
            write_patches(p, image, &list)?;
            t.owner = module;
            t.detours = detours;
            t.order_at = order_at;
            Role::Owner
        } else {
            let list = patches(profile, image, &t.detours, t.order_at);
            check_patches(p, image, &list, true)?;
            if t.owner != module && !p.pin() {
                return Err(DatalogError::Pin);
            }
            if t.owner == module {
                Role::Owner
            } else {
                Role::Adopted
            }
        };
        let mut opened = Opened {
            role,
            entries: 0,
            refused: Vec::new(),
        };
        for e in self.entries {
            if opened.entries == SLOTS {
                opened.refused.push((e.record, Refusal::Full));
                continue;
            }
            let own = matches!(e.category, Category::Own(_));
            match t.register(module, e.record, e.category.number(), own, e.clip, e.pages) {
                Ok(_) => opened.entries += 1,
                Err(why) => opened.refused.push((e.record, why)),
            }
        }
        drop(t);
        let _ = self.bound.set(Bound {
            table: section,
            module,
            image,
        });
        Ok(opened)
    }

    fn bound(&self) -> Result<Bound, DatalogError> {
        self.bound.get().copied().ok_or(DatalogError::NotOpen)
    }

    /// Run `f` on this book's live record `record`.
    fn with_record<R>(
        &self,
        record: &str,
        f: impl FnOnce(&mut Table, usize) -> Result<R, DatalogError>,
    ) -> Result<R, DatalogError> {
        let b = self.bound()?;
        let mut t = b.table.lock();
        let i = t
            .own(b.module, record.as_bytes())
            .ok_or(DatalogError::Unknown)?;
        if !t.records[i].live() {
            return Err(DatalogError::Off);
        }
        f(&mut t, i)
    }

    fn check_page(t: &Table, i: usize, page: u8) -> Result<(), DatalogError> {
        if page == 0 || page > t.records[i].pages {
            return Err(DatalogError::Page(page));
        }
        Ok(())
    }

    /// Unlock page `page` (1-based) of `record`, on the game thread. A new
    /// page clears "read" (NEW shows again) and posts the "Datalog updated"
    /// notice when the game's Datalog command is unlocked.
    pub fn unlock(&self, record: &str, page: u8) -> Result<Change, DatalogError> {
        let changed = self.with_record(record, |t, i| {
            Self::check_page(t, i, page)?;
            Ok(t.unlock(i, page))
        })?;
        if !changed {
            return Ok(Change::Unchanged);
        }
        let image = self.bound()?.image;
        let _ = with_process(|p| Ok(p.notice(image)));
        Ok(Change::Changed)
    }

    /// Lock page `page` of `record`; with no page left the entry is closed.
    pub fn lock(&self, record: &str, page: u8) -> Result<Change, DatalogError> {
        self.with_record(record, |t, i| {
            Self::check_page(t, i, page)?;
            Ok(change(t.lock_page(i, page)))
        })
    }

    /// Lock every page of `record` (the entry leaves the Datalog).
    pub fn close(&self, record: &str) -> Result<Change, DatalogError> {
        self.with_record(record, |t, i| Ok(change(t.close(i))))
    }

    /// The unlocked pages of `record` (bit `k`: page `k + 1`).
    pub fn pages(&self, record: &str) -> Option<u16> {
        self.with_record(record, |t, i| Ok(t.records[i].mask)).ok()
    }

    /// Whether `record` was read since its last new page.
    pub fn is_read(&self, record: &str) -> Option<bool> {
        self.with_record(record, |t, i| Ok(t.records[i].flags & registry::READ != 0))
            .ok()
    }

    /// The unit's save-event handler calls this (the per-save store).
    pub fn on_event(&self, event: &SaveEvent) -> i32 {
        self.store.get().map_or(0, |s| s.on_event(event))
    }

    /// Shutdown: remove this unit's entries and category claims (they
    /// leave the Datalog; the patches stay, they answer the game's own
    /// entries with the game's code). How many entries.
    pub fn shutdown(&self) -> usize {
        self.bound
            .get()
            .map_or(0, |b| b.table.lock().remove(b.module))
    }

    fn set_all(&self, slots: &[[u8; SLOT_BYTES]]) {
        let Some(b) = self.bound.get() else {
            return;
        };
        let mut t = b.table.lock();
        for e in self.entries {
            let Some(i) = t.own(b.module, e.record.as_bytes()) else {
                continue;
            };
            let hash = per_save::fnv1a(e.record.as_bytes()).to_le_bytes();
            let slot = slots.iter().find(|s| s[..4] == hash);
            let r = &mut t.records[i];
            let all = ((1u32 << r.pages) - 1) as u16;
            r.mask = slot.map_or(0, |s| u16::from_le_bytes([s[4], s[5]]) & all);
            r.flags &= !registry::READ;
            if slot.is_some_and(|s| s[6] & SLOT_READ != 0) {
                r.flags |= registry::READ;
            }
        }
    }

    fn carried(&self) -> std::sync::MutexGuard<'_, Vec<[u8; SLOT_BYTES]>> {
        self.carry.lock().unwrap_or_else(|e| e.into_inner())
    }
}

fn change(changed: bool) -> Change {
    if changed {
        Change::Changed
    } else {
        Change::Unchanged
    }
}

impl Adapter for Book {
    fn version(&self) -> u8 {
        VERSION
    }

    fn payload_bytes(&self) -> usize {
        SLOTS * SLOT_BYTES
    }

    fn layout_hash(&self) -> u32 {
        layout_hash()
    }

    fn capture(&self) -> Body {
        let mut slots: Vec<[u8; SLOT_BYTES]> = Vec::new();
        if let Some(b) = self.bound.get() {
            let t = b.table.lock();
            for e in self.entries {
                let Some(i) = t.own(b.module, e.record.as_bytes()) else {
                    continue;
                };
                let r = &t.records[i];
                let mut s = [0u8; SLOT_BYTES];
                s[..4].copy_from_slice(&per_save::fnv1a(e.record.as_bytes()).to_le_bytes());
                s[4..6].copy_from_slice(&r.mask.to_le_bytes());
                s[6] = if r.flags & registry::READ != 0 {
                    SLOT_READ
                } else {
                    0
                };
                slots.push(s);
            }
        }
        for s in self.carried().iter() {
            if !slots.iter().any(|o| o[..4] == s[..4]) {
                slots.push(*s);
            }
        }
        slots.truncate(SLOTS);
        let mut payload = vec![0u8; SLOTS * SLOT_BYTES];
        for (k, s) in slots.iter().enumerate() {
            payload[k * SLOT_BYTES..][..SLOT_BYTES].copy_from_slice(s);
        }
        Body {
            enabled: true,
            payload,
        }
    }

    fn restore(&self, body: Option<&Body>) {
        let slots: Vec<[u8; SLOT_BYTES]> = body
            .filter(|b| b.payload.len() == SLOTS * SLOT_BYTES)
            .map(|b| {
                b.payload
                    .as_chunks::<SLOT_BYTES>()
                    .0
                    .iter()
                    .copied()
                    .filter(|s| s[..4] != [0; 4])
                    .collect()
            })
            .unwrap_or_default();
        let known: Vec<[u8; 4]> = self
            .entries
            .iter()
            .map(|e| per_save::fnv1a(e.record.as_bytes()).to_le_bytes())
            .collect();
        *self.carried() = slots
            .iter()
            .filter(|s| !known.iter().any(|k| s[..4] == *k))
            .copied()
            .collect();
        self.set_all(&slots);
    }

    fn new_game(&self) {
        self.restore(None);
    }
}

#[cfg(test)]
#[path = "datalog_tests.rs"]
mod tests;
