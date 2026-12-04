//! The menu registry every unit in the game process shares.
//!
//! Several mods can add main-menu entries, and each mod DLL carries its own
//! copy of this SDK. They must not patch the same game sites twice, and the
//! 16-row list must be shared between them. So the entries live in one
//! **named shared section** per process, [`section_name`]
//! (`Local\crystalworkshop-ext-sdk.menu.<layout>.<game>.<pid>`), created by the
//! first unit that registers an entry and mapped by every later one:
//!
//! * **first installer owns the hooks.** The unit that finds no owner in
//!   the section verifies the retail bytes, writes the three patches
//!   (pointing at its own detours), pins its DLL for the process lifetime
//!   and records itself as the owner, with its detour addresses. A later
//!   unit verifies the same build and accepts the three patch sites only
//!   when they hold exactly the owner's patches; anything else fails closed.
//! * **every entry is a record** with its ID, its unit, the label and help
//!   text (copied, so nothing points into a unit that might move) and the
//!   unit's dispatch function. The owner's detours read the records and
//!   call the registering unit's dispatch on decide. Registering pins the
//!   registering DLL too, so no record ever points at unloaded code.
//! * **one lock** (a spin lock in the section) guards every read and write.
//!   The owner copies what it needs and releases it before calling a game
//!   function or a dispatch, so a callback may register or edit entries.
//! * **capacity** is per game: the 16 rows minus the game's own rows
//!   ([`super::profiles::Profile::entries`]); extra entries are refused.
//!
//! The layout is `#[repr(C)]` and versioned by [`LAYOUT`] (in the section
//! name and the header): units built with another layout use another
//! section, and the second one to patch fails its site check instead of
//! stacking hooks.
//!

/// `"WSMN"`: the section header's magic.
pub const MAGIC: u32 = u32::from_le_bytes(*b"WSMN");
/// The record layout (part of the section name).
pub const LAYOUT: u32 = 1;
/// Records in the table (one per possible row).
pub const ENTRIES: usize = super::profiles::ROWS;
/// Label bytes, NUL included.
pub const LABEL_BYTES: usize = 64;
/// Help-text bytes, NUL included.
pub const HELP_BYTES: usize = 192;
/// Message-text bytes, NUL included.
pub const MESSAGE_BYTES: usize = 256;
/// Message buffers (a ring: the game may keep a text's address while its
/// window is open, so a buffer is reused only after the next three).
pub const MESSAGES: usize = 4;
/// The first mod entry ID (retail command IDs are far below it).
pub const FIRST_ID: u32 = 0x1000;
/// The last mod entry ID.
pub const LAST_ID: u32 = 0x1fff;

/// Whether `id` is in the mod entry range.
pub const fn is_mod_id(id: u32) -> bool {
    id >= FIRST_ID && id <= LAST_ID
}

/// One entry.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Record {
    /// Its ID; 0 = a free record.
    pub id: u32,
    /// Reserved (0).
    pub flags: u32,
    /// The registering unit (its module base).
    pub module: usize,
    /// The unit's `unsafe extern "C" fn(*const Event)`.
    pub dispatch: usize,
    /// The unit's own value, handed back in the event.
    pub user: usize,
    /// NUL-terminated label (a ZTR key or literal text).
    pub label: [u8; LABEL_BYTES],
    /// NUL-terminated help text (a ZTR key or literal text).
    pub help: [u8; HELP_BYTES],
}

/// The section's contents.
#[repr(C)]
#[derive(Debug)]
pub struct Table {
    /// [`MAGIC`] once initialized.
    pub magic: u32,
    /// [`LAYOUT`].
    pub layout: u32,
    /// `size_of::<Registry>()`.
    pub size: u32,
    /// The game the section belongs to.
    pub game: u32,
    /// The unit that installed the patches (module base), 0 = none yet.
    pub owner: usize,
    /// The owner's append, decide and help detours.
    pub detours: [usize; 3],
    /// The next ID to hand out.
    pub next_id: u32,
    /// The next message buffer.
    pub next_message: u32,
    /// The entries, in registration order (free records are skipped).
    pub entries: [Record; ENTRIES],
    /// Message texts handed to the game.
    pub messages: [[u8; MESSAGE_BYTES]; MESSAGES],
}

/// A spin lock and a table: the whole contents of one shared section
/// ([`crate::shared`]).
pub use crate::shared::Shared;

/// The main-menu section: the lock and the entry [`Table`].
pub type Registry = Shared<Table>;

/// Why the registry cannot be used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RegistryError {
    /// The shared section could not be created or mapped.
    Section,
    /// The section holds another layout (a unit built with another SDK).
    Layout {
        /// Its magic.
        magic: u32,
        /// Its layout.
        layout: u32,
        /// Its size.
        size: u32,
    },
    /// The section belongs to another game.
    Game(u32),
}

impl core::fmt::Display for RegistryError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            RegistryError::Section => f.write_str("the shared menu section could not be mapped"),
            RegistryError::Layout {
                magic,
                layout,
                size,
            } => write!(
                f,
                "the shared menu section has another layout (magic {magic:#010x}, layout {layout}, {size} bytes)"
            ),
            RegistryError::Game(game) => {
                write!(f, "the shared menu section belongs to game {game}")
            }
        }
    }
}

/// Why an entry cannot be added.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InsertError {
    /// Every row the game leaves free is taken.
    Full,
    /// The ID range is used up.
    Ids,
}

/// Held lock; derefs to the table.
pub type Guard<'a, T = Table> = crate::shared::Guard<'a, T>;

impl Shared<Table> {
    /// An empty, unlocked registry (what a fresh section holds: all zero).
    pub const fn new() -> Registry {
        // SAFETY: every field is an integer or an array of integers.
        unsafe { Shared::zeroed() }
    }
}

impl Default for Registry {
    fn default() -> Self {
        Self::new()
    }
}

use crate::shared::put;

impl Table {
    /// Initialize a fresh table for `game`, or check an initialized one.
    pub fn prepare(&mut self, game: u32) -> Result<(), RegistryError> {
        let size = size_of::<Registry>() as u32;
        if self.magic == 0 && self.layout == 0 && self.size == 0 {
            self.magic = MAGIC;
            self.layout = LAYOUT;
            self.size = size;
            self.game = game;
            self.next_id = FIRST_ID;
        }
        if (self.magic, self.layout, self.size) != (MAGIC, LAYOUT, size) {
            return Err(RegistryError::Layout {
                magic: self.magic,
                layout: self.layout,
                size: self.size,
            });
        }
        if self.game != game {
            return Err(RegistryError::Game(self.game));
        }
        Ok(())
    }

    /// The live records, in registration order.
    pub fn live(&self) -> impl Iterator<Item = &Record> {
        self.entries.iter().filter(|r| r.id != 0)
    }

    /// The live record `id`.
    pub fn find(&self, id: u32) -> Option<&Record> {
        self.live().find(|r| r.id == id)
    }

    /// Add a record; at most `capacity` are live.
    pub fn insert(
        &mut self,
        capacity: usize,
        module: usize,
        dispatch: usize,
        user: usize,
        label: &str,
        help: &str,
    ) -> Result<u32, InsertError> {
        if self.live().count() >= capacity.min(ENTRIES) {
            return Err(InsertError::Full);
        }
        if !is_mod_id(self.next_id) {
            return Err(InsertError::Ids);
        }
        let id = self.next_id;
        // A free record exists: fewer than ENTRIES are live.
        let Some(record) = self.entries.iter_mut().find(|r| r.id == 0) else {
            return Err(InsertError::Full);
        };
        *record = Record {
            id,
            flags: 0,
            module,
            dispatch,
            user,
            label: [0; LABEL_BYTES],
            help: [0; HELP_BYTES],
        };
        put(&mut record.label, label);
        put(&mut record.help, help);
        self.next_id += 1;
        Ok(id)
    }

    /// Replace the help text of record `id` (of `module`, when given).
    pub fn set_help(&mut self, module: Option<usize>, id: u32, help: &str) -> bool {
        let found = self
            .entries
            .iter_mut()
            .find(|r| r.id == id && id != 0 && module.is_none_or(|m| r.module == m));
        match found {
            Some(record) => {
                put(&mut record.help, help);
                true
            }
            None => false,
        }
    }

    /// Free `module`'s record `id` (`None`: every record of `module`);
    /// returns how many were freed.
    pub fn remove(&mut self, module: usize, id: Option<u32>) -> usize {
        let mut freed = 0;
        for r in self.entries.iter_mut() {
            if r.id != 0 && r.module == module && id.is_none_or(|id| r.id == id) {
                r.id = 0;
                freed += 1;
            }
        }
        freed
    }

    /// Copy `text` into the next message buffer and return its address
    /// (stable for the section's lifetime).
    pub fn message(&mut self, text: &str) -> *const u8 {
        let slot = self.next_message as usize % MESSAGES;
        self.next_message = self.next_message.wrapping_add(1);
        put(&mut self.messages[slot], text);
        self.messages[slot].as_ptr()
    }
}

/// The section name for `game` in process `pid`, NUL-terminated UTF-16:
/// `Local\crystalworkshop-ext-sdk.menu.<LAYOUT>.<game>.<pid as 8 hex digits>`.
pub fn section_name(game: u32, pid: u32) -> Vec<u16> {
    crate::shared::section_name("menu", LAYOUT, game, pid)
}

// ---- settings rows --------------------------------------------------------

/// The first settings row ID of SDK 0.2.1 (the game's own rows are
/// 0..=0x1c); [`super::add_setting`] adds no rows since 0.3.0.
pub const FIRST_SETTING_ID: u32 = 0x2000;
/// The last settings row ID.
pub const LAST_SETTING_ID: u32 = 0x2fff;

/// Whether `id` is in the settings row range.
pub const fn is_setting_id(id: u32) -> bool {
    id >= FIRST_SETTING_ID && id <= LAST_SETTING_ID
}
