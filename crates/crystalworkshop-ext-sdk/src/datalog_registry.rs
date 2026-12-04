//! The Datalog's shared section and its decisions.
//!
//! Every unit's entries live in one section per process,
//! `Local\crystalworkshop-ext-sdk.datalog.<LAYOUT>.<game>.<pid>`
//! ([`crate::shared`]), so the redirects of whichever unit owns the
//! patches answer for all of them. The section holds:
//!
//! * the owner (module), its redirect addresses and the operand it wrote
//!   for the category order (later units accept only exactly these);
//! * the 16-row category order: the 13 retail rows, then 8, 9 and 15;
//! * the claims of the three categories retail never shows (8, 9, 15);
//! * one [`Record`] per registered entry: its unit, record name, category,
//!   clip index, page count and its live state (unlocked pages, read).
//!
//! The decisions ([`Table::is_open`], [`Table::open_write`], …) are plain
//! functions of the table, the same for the live redirects and the fake
//! game of [`crate::testing`]. Each answers [`Answer::Retail`] (or `None`)
//! for anything that is not a registered entry, so the game's own code
//! runs with the game's own arguments. **No decision ever writes the
//! save:** a registered entry's state is only this table (and the unit's
//! per-save host storage).
use super::profiles::save;
use crate::shared::{Header, Shared};

/// `"WSDL"`: the section header's magic.
pub const MAGIC: u32 = u32::from_le_bytes(*b"WSDL");
/// The table layout (part of the section name).
pub const LAYOUT: u32 = 1;
/// Entry records in the table (all units together).
pub const RECORDS: usize = 128;
/// Datalog categories (the record field is 4 bits).
pub const CATEGORIES: usize = 16;
/// Clip indices per category group.
pub const CLIPS: u32 = 64;
/// Most pages of one entry (body keys `…p0` to `…p9`).
pub const MAX_PAGES: u8 = 10;
/// Longest record name (`#10` must still fit a 16-byte name).
pub const MAX_RECORD: usize = 13;
/// The categories retail never shows; a unit may own one.
pub const OWN: [u8; 3] = [8, 9, 15];
/// The SDK's category rows: retail's 13 (`0114b9b8`), then 8, 9 and 15.
pub const ORDER: [u32; CATEGORIES] = [7, 6, 4, 0, 1, 2, 3, 5, 10, 12, 13, 11, 14, 8, 9, 15];
/// The key a page past the unlocked ones gets (it does not exist, so the
/// game's page loop stops there).
pub const NO_PAGE: &[u8] = b"$_wsdk_none\0";

/// Record flag: the entry takes part.
pub const ENABLED: u8 = 1;
/// Record flag: the entry was read since its last unlock.
pub const READ: u8 = 2;
/// Record flag: its game record is missing or has other category bits
/// (found at the first Datalog opening); the game's own answers apply.
pub const UNRESOLVED: u8 = 4;

/// Table flag: the records were checked against the game's records.
pub const RESOLVED: u32 = 1;

/// The highest clip index the game uses per category (`-1`: none). A unit's
/// clip must be above it and below 64, so a category's list (64 entries,
/// `AutoClip_CollectOpenClipsForCategory` does not check) never holds more
/// than 64. Category 8's 18 is category 7's spill (clips 64..=82).
pub const RETAIL_MAX: [i8; CATEGORIES] = [
    12, 25, 19, 12, 23, 13, 44, -1, 18, -1, 11, 4, 26, 38, -1, -1,
];

/// One entry (C layout: every unit's SDK copy reads it).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Record {
    /// The registering unit (its module base); 0 = a free record.
    pub module: usize,
    /// The record name, NUL-padded.
    pub name: [u8; 16],
    /// Its category.
    pub category: u8,
    /// Its clip index.
    pub clip: u8,
    /// Its page count (1..=10).
    pub pages: u8,
    /// [`ENABLED`], [`READ`], [`UNRESOLVED`].
    pub flags: u8,
    /// Unlocked pages: bit `k` is body key `…p<k>` (page `k + 1`).
    pub mask: u16,
    /// Reserved (0).
    pub reserved: u16,
}

impl Record {
    /// The record name up to its first NUL.
    pub fn name(&self) -> &[u8] {
        crate::ui::name_bytes(&self.name)
    }

    /// Whether the entry answers (enabled and resolved).
    pub const fn live(&self) -> bool {
        self.module != 0 && self.flags & ENABLED != 0 && self.flags & UNRESOLVED == 0
    }

    /// Whether any page is unlocked.
    pub const fn open(&self) -> bool {
        self.mask != 0
    }

    /// Whether the entry shows NEW: open and not read.
    pub const fn is_new(&self) -> bool {
        self.open() && self.flags & READ == 0
    }
}

/// The section's contents.
#[repr(C)]
pub struct Table {
    /// Magic [`MAGIC`], [`LAYOUT`], size and game.
    pub header: Header,
    /// The unit that wrote the patches (module base); 0 = none yet.
    pub owner: usize,
    /// [`RESOLVED`].
    pub flags: u32,
    /// The category order operand the owner wrote (an address).
    pub order_at: usize,
    /// The owner's redirects, in [`super::profiles::call`] order.
    pub detours: [usize; super::profiles::call::COUNT],
    /// The category rows the patched list reads.
    pub order: [u32; CATEGORIES],
    /// The units owning categories 8, 9 and 15 ([`OWN`] order); 0 = free.
    pub claims: [usize; 3],
    /// The entries.
    pub records: [Record; RECORDS],
}

/// The Datalog section: the lock and the [`Table`].
pub type Section = Shared<Table>;

impl Shared<Table> {
    /// An empty, unlocked section (what a fresh mapping holds: all zero).
    pub const fn new() -> Section {
        // SAFETY: every field is an integer or an array of integers.
        unsafe { Shared::zeroed() }
    }
}

impl Default for Section {
    fn default() -> Self {
        Self::new()
    }
}

/// Why an entry is refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// Category 7 (chapters), 14 (Enemy Intel) or one that is not a retail
    /// category (`Retail`) or not 8, 9 or 15 (`Own`).
    Category(u8),
    /// The clip index is 64 or more, or one the game itself uses.
    Clip(u8),
    /// The record name is empty, longer than [`MAX_RECORD`], or holds `#`,
    /// a NUL or a byte outside printable ASCII.
    Name,
    /// No pages, or more than [`MAX_PAGES`].
    Pages(u8),
    /// Another entry has this category and clip, or this name.
    Taken,
    /// Another unit owns the category.
    Claimed(u8),
    /// The book or the shared table is full.
    Full,
}

impl core::fmt::Display for Refusal {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Refusal::Category(c) => write!(f, "category {c} cannot take mod entries"),
            Refusal::Clip(c) => write!(f, "clip index {c} is used by the game or out of range"),
            Refusal::Name => {
                f.write_str("the record name must be 1 to 13 printable bytes without '#'")
            }
            Refusal::Pages(n) => write!(f, "{n} pages (an entry has 1 to 10)"),
            Refusal::Taken => {
                f.write_str("another entry has this record or this category and clip")
            }
            Refusal::Claimed(c) => write!(f, "category {c} belongs to another mod"),
            Refusal::Full => f.write_str("your book or the shared Datalog table is full"),
        }
    }
}

/// A game record's category and clip, when found.
pub type Found = Option<(u32, u32)>;
/// The game's record lookup by name.
pub type Lookup<'a> = dyn Fn(&[u8; 16]) -> Found + 'a;
/// Gets each entry turned off, with what the game holds.
pub type Report<'a> = dyn FnMut(&Record, Found) + 'a;

/// What a redirect does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    /// Run the game's call with its own arguments.
    Retail,
    /// This answer; the game's call does not run.
    Is(bool),
    /// This answer or the game's (the game's call runs when this is `false`).
    OrRetail(bool),
}

/// The key a page redirect asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageKey {
    /// The game's call with its own page.
    Retail,
    /// The game's call with this page instead (1-based key page).
    Page(u32),
    /// [`NO_PAGE`]: past the unlocked pages.
    Missing,
}

/// The game's normalization: clip 64 or more is the next category's group.
pub const fn normalize(category: u32, clip: u32) -> (u32, u32) {
    if clip >= CLIPS {
        (category.wrapping_add(1), clip - CLIPS)
    } else {
        (category, clip)
    }
}

/// Whether the SDK alone answers `category` (8, 9 and 15: retail never
/// shows them, and their retail bits are other categories' bits).
pub const fn served(category: u32) -> bool {
    matches!(category, 8 | 9 | 15)
}

/// `record#N` (N 1..=10, no leading zero) of a 16-byte name: the record
/// and the page.
pub fn page_name(name: &[u8]) -> Option<(&[u8], u8)> {
    let hash = name.iter().rposition(|&b| b == b'#')?;
    let (record, digits) = (&name[..hash], &name[hash + 1..]);
    let page = match digits {
        [d @ b'1'..=b'9'] => d - b'0',
        b"10" => 10,
        _ => return None,
    };
    (!record.is_empty() && record.len() <= MAX_RECORD).then_some((record, page))
}

/// Whether `name` can be a record name.
pub fn valid_name(name: &str) -> bool {
    (1..=MAX_RECORD).contains(&name.len())
        && name
            .bytes()
            .all(|b| (0x21..=0x7e).contains(&b) && b != b'#')
}

impl Table {
    fn live(&self) -> impl Iterator<Item = &Record> {
        self.records.iter().filter(|r| r.live())
    }

    /// The live entry at `(category, clip)` (normalized as the game does).
    pub fn find(&self, category: u32, clip: u32) -> Option<usize> {
        let (category, clip) = normalize(category, clip);
        self.records.iter().position(|r| {
            r.live() && u32::from(r.category) == category && u32::from(r.clip) == clip
        })
    }

    /// The live entry named `name`.
    pub fn find_name(&self, name: &[u8]) -> Option<usize> {
        self.records
            .iter()
            .position(|r| r.live() && r.name() == name)
    }

    /// The entry of `module` named `name` (live or not).
    pub fn own(&self, module: usize, name: &[u8]) -> Option<usize> {
        self.records
            .iter()
            .position(|r| r.module == module && module != 0 && r.name() == name)
    }

    /// The unit owning category `c` (8, 9, 15), or 0.
    pub fn claim_of(&self, c: u8) -> usize {
        OWN.iter()
            .position(|&o| o == c)
            .map_or(0, |i| self.claims[i])
    }

    /// Register `module`'s entry: the checks of the registration rules,
    /// then a record (claiming an own category on its first entry).
    pub fn register(
        &mut self,
        module: usize,
        name: &str,
        category: u8,
        own: bool,
        clip: u8,
        pages: u8,
    ) -> Result<usize, Refusal> {
        let c = usize::from(category);
        let allowed = if own {
            OWN.contains(&category)
        } else {
            matches!(category, 0..=6 | 10..=13)
        };
        if !allowed {
            return Err(Refusal::Category(category));
        }
        if u32::from(clip) >= CLIPS || i16::from(clip) <= i16::from(RETAIL_MAX[c]) {
            return Err(Refusal::Clip(clip));
        }
        if !valid_name(name) {
            return Err(Refusal::Name);
        }
        if pages == 0 || pages > MAX_PAGES {
            return Err(Refusal::Pages(pages));
        }
        let name = name.as_bytes();
        if self.records.iter().any(|r| {
            r.module != 0 && ((r.category == category && r.clip == clip) || r.name() == name)
        }) {
            return Err(Refusal::Taken);
        }
        let claim = OWN.iter().position(|&o| o == category);
        if let Some(i) = claim
            && self.claims[i] != 0
            && self.claims[i] != module
        {
            return Err(Refusal::Claimed(category));
        }
        let free = self
            .records
            .iter()
            .position(|r| r.module == 0)
            .ok_or(Refusal::Full)?;
        if let Some(i) = claim {
            self.claims[i] = module;
        }
        let mut record = Record {
            module,
            category,
            clip,
            pages,
            flags: ENABLED,
            ..Record::default()
        };
        record.name[..name.len()].copy_from_slice(name);
        self.records[free] = record;
        Ok(free)
    }

    /// Remove every entry and claim of `module`; how many entries.
    pub fn remove(&mut self, module: usize) -> usize {
        let mut n = 0;
        for r in self
            .records
            .iter_mut()
            .filter(|r| r.module == module && module != 0)
        {
            *r = Record::default();
            n += 1;
        }
        for c in self.claims.iter_mut().filter(|c| **c == module) {
            *c = 0;
        }
        n
    }

    /// Unlock page `page` (1-based) of entry `i`: `true` when it was locked.
    /// A new page clears "read", so the entry shows NEW again.
    pub fn unlock(&mut self, i: usize, page: u8) -> bool {
        let r = &mut self.records[i];
        if page == 0 || page > r.pages {
            return false;
        }
        let bit = 1u16 << (page - 1);
        if r.mask & bit != 0 {
            return false;
        }
        r.mask |= bit;
        r.flags &= !READ;
        true
    }

    /// Lock page `page` of entry `i`: `true` when it was unlocked.
    pub fn lock_page(&mut self, i: usize, page: u8) -> bool {
        let r = &mut self.records[i];
        if page == 0 || page > r.pages || r.mask & (1 << (page - 1)) == 0 {
            return false;
        }
        r.mask &= !(1 << (page - 1));
        true
    }

    /// Lock every page of entry `i` (and forget "read"): `true` when one
    /// was unlocked.
    pub fn close(&mut self, i: usize) -> bool {
        let r = &mut self.records[i];
        let was = r.mask != 0;
        r.mask = 0;
        r.flags &= !READ;
        was
    }

    // ---- the redirects' decisions ----------------------------------------

    /// `SaveData_IsAutoClipOpen(cat, idx)`: `Some` for a registered entry.
    pub fn is_open(&self, category: u32, clip: u32) -> Option<bool> {
        self.find(category, clip).map(|i| self.records[i].open())
    }

    /// `SaveProgress_SetAutoClipOpenBit(cat, idx, open)`: a registered entry
    /// opens page 1 or closes every page; 1 on a new unlock (as retail
    /// answers a closed → open change). `None`: the game's write.
    pub fn open_write(&mut self, category: u32, clip: u32, open: bool) -> Option<u32> {
        let i = self.find(category, clip)?;
        Some(if open {
            u32::from(self.unlock(i, 1))
        } else {
            self.close(i);
            0
        })
    }

    /// `SetBit32(bits, idx, value)` on a read mask: `true` when `bits` is
    /// a registered entry's read group (`save + 0x114 + cat·8`) and the
    /// entry took the flag; the game's write runs otherwise.
    pub fn read_write(&mut self, save: usize, bits: usize, clip: u32, value: u32) -> bool {
        let Some(category) = group(save, bits, save::READ) else {
            return false;
        };
        let Some(i) = self.find(category, clip) else {
            return false;
        };
        if value != 0 {
            self.records[i].flags |= READ;
        } else {
            self.records[i].flags &= !READ;
        }
        true
    }

    /// The category row's "any bit" test on `bits` (`save + base + cat·8`,
    /// base `0xa4` open, `0x34` debug exists): 8, 9 and 15 answer from the
    /// SDK only; other categories are retail or an open SDK entry.
    pub fn row(&self, save: usize, bits: usize, base: usize) -> Answer {
        let Some(category) = group(save, bits, base) else {
            return Answer::Retail;
        };
        let debug = base == save::EXISTS;
        let any = self
            .live()
            .any(|r| u32::from(r.category) == category && (debug || r.open()));
        match (served(category), debug) {
            (true, _) => Answer::Is(any),
            (false, true) => Answer::Retail,
            (false, false) => Answer::OrRetail(any),
        }
    }

    /// `SaveProgress_AutoClipCategoryHasNew(cat)` at a redirected call: 8,
    /// 9 and 15 from the SDK only, other categories retail or a new entry.
    pub fn category_new(&self, category: u32) -> Answer {
        let any = self
            .live()
            .any(|r| u32::from(r.category) == category && r.is_new());
        if served(category) {
            Answer::Is(any)
        } else if category < CATEGORIES as u32 {
            Answer::OrRetail(any)
        } else {
            Answer::Retail
        }
    }

    /// The pause menu's Datalog NEW: retail (which asks 0..13 but 9) or a
    /// new entry of 9 or 15 (the categories its loop never asks).
    pub fn pause_new(&self) -> bool {
        self.live()
            .any(|r| matches!(r.category, 9 | 15) && r.is_new())
    }

    /// The entry NEW badge: a registered entry's own (`!read`), else the
    /// game's `show`.
    pub fn entry_new(&self, category: u32, clip: u32, show: u32) -> u32 {
        match self.find(category, clip) {
            Some(i) => u32::from(self.records[i].flags & READ == 0),
            None => show,
        }
    }

    /// The body key of visible page `page` (1-based) of the entry at
    /// `(category, clip)`: the `page`-th unlocked key page, in key order.
    pub fn page_key(&self, category: u32, clip: u32, page: u32) -> PageKey {
        let Some(i) = self.find(category, clip) else {
            return PageKey::Retail;
        };
        let mask = self.records[i].mask;
        let mut seen = 0;
        for k in 0..u32::from(self.records[i].pages) {
            if mask & (1 << k) != 0 {
                seen += 1;
                if seen == page {
                    return PageKey::Page(k + 1);
                }
            }
        }
        PageKey::Missing
    }

    /// `setAutoClipOpenFlagById(name, open)`: `record#N` of a registered
    /// record opens or locks page N (1 on a new unlock; a page past the
    /// entry's answers 0 and changes nothing). `None`: the game's lookup.
    pub fn set_by_name(&mut self, name: &[u8], open: bool) -> Option<u32> {
        let (record, page) = page_name(name)?;
        let i = self.find_name(record)?;
        Some(if open {
            u32::from(self.unlock(i, page))
        } else {
            self.lock_page(i, page);
            0
        })
    }

    /// `getAutoClipOpenFlagById(name)`: `record#N` of a registered record
    /// answers whether page N is unlocked.
    pub fn get_by_name(&self, name: &[u8]) -> Option<u32> {
        let (record, page) = page_name(name)?;
        let r = &self.records[self.find_name(record)?];
        Some(u32::from(
            page <= r.pages && r.mask & (1 << (page - 1)) != 0,
        ))
    }

    /// The first Datalog opening: check each live entry against the game's
    /// record of its name (`lookup` gives its category and clip). A missing
    /// record or other bits disables the entry (the game's answers apply);
    /// `report` gets each one. Runs once per process.
    pub fn resolve(&mut self, lookup: &Lookup<'_>, report: &mut Report) -> usize {
        if self.flags & RESOLVED != 0 {
            return 0;
        }
        self.flags |= RESOLVED;
        let mut off = 0;
        for r in self.records.iter_mut().filter(|r| r.live()) {
            let found = lookup(&r.name);
            if found != Some((u32::from(r.category), u32::from(r.clip))) {
                r.flags |= UNRESOLVED;
                report(r, found);
                off += 1;
            }
        }
        off
    }
}

/// The category of the mask at `bits` (`save + base + cat·8`), if it is one.
pub fn group(save: usize, bits: usize, base: usize) -> Option<u32> {
    let off = bits.checked_sub(save)?.checked_sub(base)?;
    (off % save::GROUP == 0 && off / save::GROUP < CATEGORIES).then_some((off / save::GROUP) as u32)
}
