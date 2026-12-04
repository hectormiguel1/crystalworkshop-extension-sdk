//! New entries in the game's main menu, for all three games (Steam builds).
//! In FINAL FANTASY XIII this is the Items/Configuration command menu,
//! separate from the Start-button pause screen.
//!
//! ```no_run
//! use crystalworkshop_ext_sdk::menu::{self, Entry, Selected};
//!
//! fn hello(selected: &Selected) {
//!     let _ = selected.show_message("Hello from my mod!");
//! }
//!
//! fn start(init: &crystalworkshop_ext_sdk::unit::Init) -> crystalworkshop_ext_sdk::unit::InitResult {
//!     let host = init.host();
//!     let entry = Entry { label: "Hello", help: "Says hello.", on_select: hello };
//!     match menu::add_main_entry(host, &entry) {
//!         Ok(id) => host.info(format_args!("my mod: menu entry {:#x}", id.value())),
//!         Err(why) => host.warn(format_args!("my mod: no menu entry: {why}")),
//!     }
//!     Ok(())
//! }
//! ```
//!
//! [`add_main_entry`] appends a row with a label and a help text after the
//! game's own rows; choosing it calls the entry's function on the game
//! thread, where it can open a notice window ([`Selected::show_message`])
//! or change its help text ([`Selected::set_help`]).
//!
//! # How it works
//!
//! The menu is native code. The SDK redirects three places in it, each
//! verified byte for byte first ([`profiles`]):
//!
//! 1. **append**: the call that puts the cursor on row 0 after the game
//!    added its rows. The SDK adds the mod rows (the game's own add
//!    function, with IDs from [`FIRST_ID`]), then makes the original call.
//! 2. **decide**: the call that opens the selected command. The game marks
//!    the command as seen in the save's progress data before opening it, so
//!    a mod ID is answered here and never reaches that call: **no mod entry
//!    ever writes to a save**. Retail IDs pass through unchanged.
//! 3. **help**: the menu's help-line method, which looks the text up by ID
//!    without a bound. Mod IDs get their entry's text; retail IDs pass
//!    through unchanged.
//!
//! The list holds 16 rows and the game's add function does not check, so
//! each game has a fixed number of mod rows: [`capacity`] (XIII 6, XIII-2
//! 2, LIGHTNING RETURNS 6). Entries beyond it are refused, with
//! [`MenuError::Full`].
//!
//! Several mods can use this at once: the entries live in one shared table
//! per process and the first unit that registers owns the patches; see
//! [`registry`] for the design. A unit that registers an entry is pinned
//! (never unloaded) for the life of the process.
//!
//! # Texts
//!
//! A label or help text is either a **ZTR key** your mod ships (`$...`,
//! looked up by the game, so it follows the game's language) or literal
//! **printable ASCII** shown as is. A key the game cannot find may show as
//! empty. Notice texts must not contain `|` (the window splits a title and
//! choices at it).
//!
//! # Settings rows
//!
//! The Configuration lists of FINAL FANTASY XIII, XIII-2 and LIGHTNING
//! RETURNS hold Crux's shared Mod Settings menu, fed by
//! [`settings!`](crate::settings!) providers (one per game). [`add_setting`]
//! is kept for older units and refuses with [`MenuError::SettingsProvider`];
//! since 0.4.0 the SDK has no Configuration-list hooks. Declare a provider
//! instead:
//!
//! ```no_run
//! use core::sync::atomic::{AtomicBool, Ordering};
//! static LOUD: AtomicBool = AtomicBool::new(false);
//!
//! crystalworkshop_ext_sdk::settings! {
//!     pub mod menu {
//!         id: "example.loud",
//!         name: "Loud Mode",
//!         author: "Example",
//!         release: "1.0.0",
//!         help: "Louder.",
//!         game: crystalworkshop_ext_sdk::abi::GAME_LR,
//!         controls: |b| b
//!             .section("general", "General", "")
//!             .checkbox("loud", "Loud mode", "Louder.",
//!                 || LOUD.load(Ordering::Relaxed),
//!                 |on| LOUD.store(on, Ordering::Relaxed)),
//!     }
//! }
//!
//! const TAG: crystalworkshop_ext_sdk::log::Tag = crystalworkshop_ext_sdk::log::Tag::new("loud mode", "1.0.0");
//!
//! fn start(init: &crystalworkshop_ext_sdk::unit::Init) -> crystalworkshop_ext_sdk::unit::InitResult {
//!     init.register_settings(TAG, menu::ID, menu::query);
//!     Ok(())
//! }
//! # fn main() {}
//! ```
//!
//! # Not covered
//!
//! * Microsoft Store builds: not profiled; [`add_main_entry`] fails closed
//!   with an unknown-build error.
//! * Whether rows beyond the game's own fit its menu panel art was not
//!   checked in game.
use crate::host::Host;
use crate::image::Image;
use crate::sites::{self, Memory, Problem};
use core::fmt;
use std::cell::RefCell;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;

#[path = "menu_profiles.rs"]
pub mod profiles;
#[path = "menu_registry.rs"]
pub mod registry;

#[cfg(all(windows, target_arch = "x86"))]
#[path = "menu_native.rs"]
mod native;

use profiles::{Layout, Profile, ROWS};
pub use registry::{FIRST_ID, LAST_ID, is_mod_id};
pub use registry::{FIRST_SETTING_ID, LAST_SETTING_ID, is_setting_id};
use registry::{InsertError, Registry, RegistryError};

/// A registered entry: its ID and game.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct MenuId {
    id: u32,
    game: u32,
}

impl MenuId {
    /// The command ID the row carries ([`FIRST_ID`]..=[`LAST_ID`]).
    pub const fn value(self) -> u32 {
        self.id
    }

    /// The game it was registered in.
    pub const fn game(self) -> u32 {
        self.game
    }
}

/// What runs when the player chooses an entry (on the game thread, inside
/// the menu's input handling: keep it short). A panic is caught.
pub type OnSelect = fn(&Selected);

/// One main-menu entry.
#[derive(Clone, Copy, Debug)]
pub struct Entry<'a> {
    /// The row label: a ZTR key or printable ASCII, 1..=63 bytes.
    pub label: &'a str,
    /// The help line: a ZTR key or printable ASCII, 0..=191 bytes.
    pub help: &'a str,
    /// Called when the entry is chosen.
    pub on_select: OnSelect,
}

/// The event the hook owner hands a unit's dispatch function (C ABI: the
/// owner may be another unit, built with another compiler).
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Event {
    /// `size_of::<Event>()`.
    pub size: u32,
    /// The chosen entry.
    pub id: u32,
    /// The game.
    pub game: u32,
    /// The menu object.
    pub menu: usize,
    /// The main image's load address.
    pub image_base: usize,
    /// The shared table.
    pub registry: *const Registry,
    /// The registering unit's value from its record.
    pub user: usize,
}

/// A unit's dispatch function, stored in its records.
pub type DispatchFn = unsafe extern "C" fn(*const Event);

/// The chosen entry, handed to its [`OnSelect`].
pub struct Selected {
    id: MenuId,
    menu: usize,
    base: usize,
    registry: &'static Registry,
}

impl Selected {
    /// The entry.
    pub const fn id(&self) -> MenuId {
        self.id
    }

    /// The game.
    pub const fn game(&self) -> u32 {
        self.id.game
    }

    /// The native menu object for an independently verified native adapter.
    ///
    /// # Safety
    /// Only dereference this address during the selection callback, on the
    /// game thread, using the verified build's layout. Retaining it requires
    /// a destruction hook; the SDK does not extend the menu's lifetime.
    pub const unsafe fn native_menu_object(&self) -> usize {
        self.menu
    }

    /// Open the game's notice window with `text` (a ZTR key or printable
    /// ASCII without `|`, 1..=255 bytes). The player closes it as usual.
    pub fn show_message(&self, text: &str) -> Result<(), MenuError> {
        check_text(text, registry::MESSAGE_BYTES - 1, false, false)?;
        let profile = profile_of(self.id.game)?;
        let ptr = self.registry.lock().message(text);
        with_platform(|p| {
            p.show_message(profile, self.base, self.menu, ptr);
            Ok(())
        })
    }

    /// Replace this entry's help text (shown again right after the entry's
    /// function returns).
    pub fn set_help(&self, text: &str) -> Result<(), MenuError> {
        check_text(text, registry::HELP_BYTES - 1, true, true)?;
        if self.registry.lock().set_help(None, self.id.id, text) {
            Ok(())
        } else {
            Err(MenuError::Unknown(self.id))
        }
    }
}

/// Why a text is refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextError {
    /// Empty where a text is required.
    Empty,
    /// Longer than the record holds.
    TooLong {
        /// The most bytes.
        max: usize,
    },
    /// A byte outside printable ASCII (`0x20..=0x7e`).
    NotPrintable,
    /// A `|` in a notice text.
    Bar,
}

impl fmt::Display for TextError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TextError::Empty => f.write_str("the text is empty"),
            TextError::TooLong { max } => write!(f, "the text is longer than {max} bytes"),
            TextError::NotPrintable => f.write_str("the text is not printable ASCII"),
            TextError::Bar => f.write_str("a notice text cannot contain '|'"),
        }
    }
}

fn check_text(text: &str, max: usize, empty: bool, bar: bool) -> Result<(), TextError> {
    if text.is_empty() && !empty {
        return Err(TextError::Empty);
    }
    if text.len() > max {
        return Err(TextError::TooLong { max });
    }
    if !text.bytes().all(|b| (0x20..=0x7e).contains(&b)) {
        return Err(TextError::NotPrintable);
    }
    if !bar && text.contains('|') {
        return Err(TextError::Bar);
    }
    Ok(())
}

/// Why the menu refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuError {
    /// Not inside the game (a host build without [`crate::testing::FakeGame`]).
    NotNative,
    /// No profile for this game.
    UnsupportedGame(u32),
    /// A verified site does not match: another build (Microsoft Store
    /// builds are not profiled) or another mod's patch.
    Site {
        /// What the site is.
        name: &'static str,
        /// Its RVA.
        rva: u32,
        /// What is wrong.
        problem: Problem,
    },
    /// A label, help or notice text is refused.
    Text(TextError),
    /// The shared table cannot be used.
    Registry(RegistryError),
    /// Every mod row of this game is taken.
    Full {
        /// The game's mod rows.
        capacity: usize,
    },
    /// Writing a patch failed (everything written was restored).
    Patch {
        /// The site.
        name: &'static str,
        /// Its RVA.
        rva: u32,
    },
    /// The unit could not be pinned in memory.
    Pin,
    /// No entry with this ID belongs to the unit.
    Unknown(MenuId),
    /// This game's Configuration list is the shared Mod Settings menu: add
    /// settings with a [`settings!`](crate::settings!) provider instead.
    SettingsProvider {
        /// The game.
        game: u32,
    },
    /// A settings row's [`SettingKind`] is refused.
    Kind(KindError),
    /// No settings row with this ID belongs to the unit.
    UnknownSetting(SettingId),
}

impl From<TextError> for MenuError {
    fn from(e: TextError) -> Self {
        MenuError::Text(e)
    }
}

impl From<RegistryError> for MenuError {
    fn from(e: RegistryError) -> Self {
        MenuError::Registry(e)
    }
}

impl fmt::Display for MenuError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            MenuError::NotNative => f.write_str("not running inside the game"),
            MenuError::UnsupportedGame(g) => write!(f, "game {g} has no menu profile"),
            MenuError::Site { name, rva, problem } => write!(
                f,
                "{name} @ RVA {rva:#x}: {problem} (only the Steam builds are profiled)"
            ),
            MenuError::Text(e) => e.fmt(f),
            MenuError::Registry(e) => e.fmt(f),
            MenuError::Full { capacity } => {
                write!(
                    f,
                    "all {capacity} mod rows of this menu are taken; entry refused"
                )
            }
            MenuError::Patch { name, rva } => {
                write!(f, "{name} @ RVA {rva:#x}: patch write failed")
            }
            MenuError::Pin => f.write_str("the unit could not be pinned in memory"),
            MenuError::Unknown(id) => write!(f, "no entry {:#x} of this unit", id.id),
            MenuError::SettingsProvider { game } => write!(
                f,
                "game {game}'s Configuration list is the shared Mod Settings menu: register a settings! provider instead"
            ),
            MenuError::Kind(e) => e.fmt(f),
            MenuError::UnknownSetting(id) => {
                write!(f, "no setting {:#x} of this unit", id.value())
            }
        }
    }
}

/// How many mod entries `game`'s main menu takes (`None`: no profile).
pub fn capacity(game: u32) -> Option<usize> {
    profiles::for_game(game).map(Profile::entries)
}

fn profile_of(game: u32) -> Result<&'static Profile, MenuError> {
    profiles::for_game(game).ok_or(MenuError::UnsupportedGame(game))
}

/// Add a main-menu entry for the game `host` runs. Verifies the build,
/// installs the shared patches when no unit has yet, and appends the
/// record; the row appears the next time the menu opens. A refusal is
/// meant to be logged; the unit can keep running without its entry.
pub fn add_main_entry(host: &Host, entry: &Entry<'_>) -> Result<MenuId, MenuError> {
    with_platform(|p| add(p, host, entry))
}

/// Replace the help text of the unit's entry `id`.
pub fn set_help(id: MenuId, help: &str) -> Result<(), MenuError> {
    check_text(help, registry::HELP_BYTES - 1, true, true)?;
    with_platform(|p| {
        let module = p.module();
        if p.registry(id.game)?
            .lock()
            .set_help(Some(module), id.id, help)
        {
            Ok(())
        } else {
            Err(MenuError::Unknown(id))
        }
    })
}

/// Remove the unit's entry `id`; its row is gone the next time the menu
/// opens (until then choosing it does nothing).
pub fn remove(id: MenuId) -> Result<(), MenuError> {
    with_platform(|p| {
        let module = p.module();
        match p.registry(id.game)?.lock().remove(module, Some(id.id)) {
            0 => Err(MenuError::Unknown(id)),
            _ => Ok(()),
        }
    })
}

/// Remove every main-menu entry of the unit in `game` (for `shutdown`);
/// returns how many there were. The patches stay: they pass retail IDs
/// through.
pub fn remove_all(game: u32) -> usize {
    with_platform(|p| {
        let module = p.module();
        Ok(p.registry(game)
            .map(|r| r.lock().remove(module, None))
            .unwrap_or(0))
    })
    .unwrap_or(0)
}

// ---- settings rows: refused (Crux's Mod Settings menu owns the lists) ----

/// What a settings row holds (kept for [`add_setting`], which refuses
/// every row).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingKind<'a> {
    /// Off (0) or on (1).
    Toggle,
    /// One of these texts; the value is the index.
    Choice(&'a [&'a str]),
    /// A number `min..=max`, advanced by `step`.
    Range {
        /// The smallest value.
        min: i32,
        /// The largest value.
        max: i32,
        /// The step.
        step: i32,
    },
}

/// One row of a Configuration list (kept for [`add_setting`], which
/// refuses every row).
#[derive(Clone, Copy, Debug)]
pub struct Setting<'a> {
    /// The row label.
    pub label: &'a str,
    /// The help line.
    pub help: &'a str,
    /// What the row holds.
    pub kind: SettingKind<'a>,
    /// The current value.
    pub get: fn() -> i32,
    /// Store a new value.
    pub set: fn(i32),
}

/// A settings row: its ID and game. [`add_setting`] never returns one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SettingId {
    id: u32,
    game: u32,
}

impl SettingId {
    /// The row ID ([`FIRST_SETTING_ID`]..=[`LAST_SETTING_ID`]).
    pub const fn value(self) -> u32 {
        self.id
    }

    /// The game.
    pub const fn game(self) -> u32 {
        self.game
    }
}

/// Why a [`SettingKind`] was refused (SDK 0.2.1; no longer reported).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KindError {
    /// A choice without texts, or with too many.
    Choices {
        /// How many were given.
        count: usize,
    },
    /// A choice text is refused.
    ChoiceText(TextError),
    /// A range with `min > max` or `step < 1`.
    Range,
}

impl fmt::Display for KindError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            KindError::Choices { count } => write!(f, "a choice needs 1..=8 texts, not {count}"),
            KindError::ChoiceText(e) => write!(f, "a choice text: {e}"),
            KindError::Range => f.write_str("a range needs min <= max and step >= 1"),
        }
    }
}

/// [`SettingEvent::op`]: fill [`SettingEvent::value`] from the getter.
pub const SETTING_GET: u32 = 1;
/// [`SettingEvent::op`]: hand [`SettingEvent::value`] to the setter.
pub const SETTING_SET: u32 = 2;

/// The settings event of SDK 0.2.1's shared Configuration-list hooks (C
/// ABI); no SDK since 0.4.0 sends it.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct SettingEvent {
    /// `size_of::<SettingEvent>()`.
    pub size: u32,
    /// [`SETTING_GET`] or [`SETTING_SET`].
    pub op: u32,
    /// The row.
    pub id: u32,
    /// The game.
    pub game: u32,
    /// The value (in for a set, out for a get).
    pub value: i32,
    /// Reserved (0).
    pub reserved: u32,
    /// The registering unit's getter.
    pub get: usize,
    /// The registering unit's setter.
    pub set: usize,
}

/// A unit's settings dispatch function of SDK 0.2.1.
pub type SettingDispatchFn = unsafe extern "C" fn(*mut SettingEvent) -> u32;

/// How many settings rows `game`'s Configuration list takes: `None` for
/// every game (their lists are Crux's Mod Settings menu).
pub const fn setting_capacity(_game: u32) -> Option<usize> {
    None
}

/// Refused: the Configuration lists of XIII, XIII-2 and LIGHTNING RETURNS
/// are Crux's shared Mod Settings menu, so every game answers
/// [`MenuError::SettingsProvider`] (register a [`settings!`](crate::settings!)
/// provider with [`crate::unit::Init::register_settings`]); another game ID
/// is [`MenuError::UnsupportedGame`].
pub fn add_setting(host: &Host, _setting: &Setting<'_>) -> Result<SettingId, MenuError> {
    let game = host.game();
    match profiles::for_game(game) {
        Some(_) => Err(MenuError::SettingsProvider { game }),
        None => Err(MenuError::UnsupportedGame(game)),
    }
}

/// Refused: no settings row belongs to the unit ([`add_setting`] adds
/// none).
pub fn set_setting_help(id: SettingId, _help: &str) -> Result<(), MenuError> {
    Err(MenuError::UnknownSetting(id))
}

/// Refused: no settings row belongs to the unit ([`add_setting`] adds
/// none).
pub fn remove_setting(id: SettingId) -> Result<(), MenuError> {
    Err(MenuError::UnknownSetting(id))
}

// ---- the engine: portable, driven by the native hooks or the fake game ----

/// Where the hooks' state lives: the patch owner's view of its game.
#[derive(Clone, Copy)]
pub(crate) struct Owner {
    pub(crate) profile: &'static Profile,
    pub(crate) base: usize,
    pub(crate) registry: &'static Registry,
    pub(crate) host: Option<Host>,
}

/// The process the engine runs in: the live game or a fake.
pub(crate) trait Platform {
    /// Copy main-image bytes at `rva`.
    fn read(&self, image: Image, rva: u32, out: &mut [u8]) -> bool;
    /// Write main-image bytes at `rva`.
    fn write(&self, image: Image, rva: u32, bytes: &[u8]) -> bool;
    /// What the site policy may consult.
    fn memory(&self) -> &dyn Memory;
    /// The shared table for `game`.
    fn registry(&self, game: u32) -> Result<&'static Registry, RegistryError>;
    /// This unit's identity (its module base).
    fn module(&self) -> usize;
    /// This unit's append, decide and help detours for `game`.
    fn detours(&self, game: u32) -> [usize; 3];
    /// Keep this unit loaded for the process lifetime.
    fn pin(&self) -> bool;
    /// This unit now owns the patches of `owner.profile.game`.
    fn adopt(&self, owner: Owner);
    /// Open the notice window.
    fn show_message(&self, profile: &'static Profile, base: usize, menu: usize, text: *const u8);
}

/// The game functions and memory the hooks use.
pub(crate) trait GameOps {
    fn read_u32(&self, at: usize) -> Option<u32>;
    fn add_item(&self, list: usize, text: *const u8, id: u32);
    fn set_help(&self, text: *const u8);
}

thread_local! {
    static TEST_PLATFORM: RefCell<Option<Rc<dyn Platform>>> = const { RefCell::new(None) };
}

/// Install this thread's fake platform.
pub(crate) fn set_test_platform(platform: Rc<dyn Platform>) {
    TEST_PLATFORM.with(|t| *t.borrow_mut() = Some(platform));
}

/// Remove this thread's fake platform when it is the one at `platform`.
pub(crate) fn clear_test_platform(platform: *const ()) {
    TEST_PLATFORM.with(|t| {
        let mut t = t.borrow_mut();
        if t.as_ref()
            .is_some_and(|p| Rc::as_ptr(p) as *const () == platform)
        {
            *t = None;
        }
    });
}

fn with_platform<R>(f: impl FnOnce(&dyn Platform) -> Result<R, MenuError>) -> Result<R, MenuError> {
    if let Some(p) = TEST_PLATFORM.with(|t| t.borrow().clone()) {
        return f(&*p);
    }
    #[cfg(all(windows, target_arch = "x86"))]
    {
        f(&native::Live)
    }
    #[cfg(not(all(windows, target_arch = "x86")))]
    {
        let _ = f;
        Err(MenuError::NotNative)
    }
}

fn site_error(name: &'static str, rva: u32, problem: Problem) -> MenuError {
    MenuError::Site { name, rva, problem }
}

/// The identity sites, the called functions and the global loads.
pub(crate) fn verify_build(
    p: &dyn Platform,
    image: Image,
    profile: &Profile,
) -> Result<(), MenuError> {
    verify_sites(p, image, profile.sites, profile.pointers)
}

/// `sites` (with the site policy) and the global loads in `pointers`
/// (against the loaded base).
pub(crate) fn verify_sites(
    p: &dyn Platform,
    image: Image,
    sites: &[sites::Site],
    pointers: &[profiles::Pointer],
) -> Result<(), MenuError> {
    let read = |rva: u32, out: &mut [u8]| p.read(image, rva, out);
    for site in sites {
        sites::check(site, image, &read, p.memory())
            .map_err(|e| site_error(site.name, site.rva, e))?;
    }
    for ptr in pointers {
        let mut found = [0u8; 8];
        let n = ptr.prefix.len() + 4;
        let window = &mut found[..n];
        if !image.contains(ptr.rva, n) || !read(ptr.rva, window) {
            return Err(site_error(ptr.name, ptr.rva, Problem::OutsideImage));
        }
        let address = (image.address(ptr.target) as u32).to_le_bytes();
        if window[..ptr.prefix.len()] != *ptr.prefix || window[ptr.prefix.len()..] != address {
            return Err(site_error(ptr.name, ptr.rva, Problem::Bytes));
        }
    }
    Ok(())
}

/// A site the hooks redirect, with the detour it leads to once patched.
#[derive(Clone, Copy)]
pub(crate) enum Patch {
    /// A `call rel32` whose operand is rewritten.
    Call(profiles::CallPatch, usize),
    /// A vtable slot whose value is replaced.
    Slot(profiles::SlotPatch, usize),
}

impl Patch {
    fn name(&self) -> &'static str {
        match self {
            Patch::Call(c, _) => c.name,
            Patch::Slot(s, _) => s.name,
        }
    }

    /// `(rva, patched bytes, retail bytes)` of the 4 bytes written.
    fn bytes(&self, image: Image) -> (u32, [u8; 4], [u8; 4]) {
        match *self {
            Patch::Call(call, detour) => {
                let new = profiles::call_bytes(image.address(call.rva) as u32, detour as u32);
                let old = call.retail();
                (
                    call.rva + 1,
                    [new[1], new[2], new[3], new[4]],
                    [old[1], old[2], old[3], old[4]],
                )
            }
            Patch::Slot(slot, detour) => (
                slot.rva,
                (detour as u32).to_le_bytes(),
                (image.address(slot.target) as u32).to_le_bytes(),
            ),
        }
    }

    /// The whole site: its RVA and length (a call's opcode is checked too).
    fn span(&self) -> (u32, usize) {
        match self {
            Patch::Call(c, _) => (c.rva, 5),
            Patch::Slot(s, _) => (s.rva, 4),
        }
    }
}

/// Every patch site holds its retail bytes, or (`owned`) exactly the
/// owner's patch.
pub(crate) fn check_sites(
    p: &dyn Platform,
    image: Image,
    patches: &[Patch],
    owned: bool,
) -> Result<(), MenuError> {
    for patch in patches {
        let (rva, len) = patch.span();
        let mut buffer = [0u8; 5];
        let found = &mut buffer[..len];
        if !image.contains(rva, len) || !p.read(image, rva, found) {
            return Err(site_error(patch.name(), rva, Problem::OutsideImage));
        }
        let (_, new, old) = patch.bytes(image);
        let want = if owned { new } else { old };
        let opcode = len == 4 || found[0] == 0xe8;
        if !opcode || found[len - 4..] != want {
            return Err(site_error(patch.name(), rva, Problem::Bytes));
        }
    }
    Ok(())
}

/// Write every patch; on a failure restore what was written.
pub(crate) fn write_sites(
    p: &dyn Platform,
    image: Image,
    patches: &[Patch],
) -> Result<(), MenuError> {
    for (done, patch) in patches.iter().enumerate() {
        let (rva, new, _) = patch.bytes(image);
        if !p.write(image, rva, &new) {
            for earlier in patches[..done].iter().rev() {
                let (rva, _, old) = earlier.bytes(image);
                p.write(image, rva, &old);
            }
            return Err(MenuError::Patch {
                name: patch.name(),
                rva,
            });
        }
    }
    Ok(())
}

/// The main menu's three patches, leading to `detours`.
fn main_patches(profile: &Profile, detours: [usize; 3]) -> [Patch; 3] {
    [
        Patch::Call(profile.append, detours[0]),
        Patch::Call(profile.decide, detours[1]),
        Patch::Slot(profile.help, detours[2]),
    ]
}

/// [`add_main_entry`] on `p`.
pub(crate) fn add(p: &dyn Platform, host: &Host, entry: &Entry<'_>) -> Result<MenuId, MenuError> {
    check_text(entry.label, registry::LABEL_BYTES - 1, false, true)?;
    check_text(entry.help, registry::HELP_BYTES - 1, true, true)?;
    let game = host.game();
    let profile = profile_of(game)?;
    let image = host.image();
    verify_build(p, image, profile)?;
    let registry = p.registry(game)?;
    let module = p.module();
    let mut table = registry.lock();
    table.prepare(game)?;
    let mut hooked = false;
    if table.owner == 0 {
        let detours = p.detours(game);
        let patches = main_patches(profile, detours);
        check_sites(p, image, &patches, false)?;
        if !p.pin() {
            return Err(MenuError::Pin);
        }
        // The hooks read the owner state, so it is in place before any patch.
        p.adopt(Owner {
            profile,
            base: image.base,
            registry,
            host: Some(*host),
        });
        write_sites(p, image, &patches)?;
        table.owner = module;
        table.detours = detours;
        hooked = true;
    } else {
        check_sites(p, image, &main_patches(profile, table.detours), true)?;
        if !p.pin() {
            return Err(MenuError::Pin);
        }
    }
    let capacity = profile.entries();
    let id = table
        .insert(
            capacity,
            module,
            dispatch as DispatchFn as usize,
            entry.on_select as usize,
            entry.label,
            entry.help,
        )
        .map_err(|e| match e {
            InsertError::Full | InsertError::Ids => MenuError::Full { capacity },
        })?;
    let live = table.live().count();
    drop(table);
    if hooked {
        host.info(format_args!(
            "menu: {} main menu hooked (append, decide, help); mod IDs never reach the save write",
            profile.title
        ));
    }
    host.info(format_args!(
        "menu: entry {id:#x} {:?} added ({live} of {capacity} mod rows)",
        entry.label
    ));
    Ok(MenuId { id, game })
}

/// Every unit's dispatch: run the entry's [`OnSelect`] (from `user`),
/// catching a panic.
///
/// # Safety
/// `event` is null or a valid [`Event`] whose `user` is an [`OnSelect`] of
/// this unit and whose `registry` is the shared table.
pub(crate) unsafe extern "C" fn dispatch(event: *const Event) {
    // SAFETY: caller contract.
    let Some(e) = (unsafe { event.as_ref() }) else {
        return;
    };
    if (e.size as usize) < size_of::<Event>() || e.user == 0 || e.registry.is_null() {
        return;
    }
    // SAFETY: `user` was stored from an `OnSelect` by this unit's `add`.
    let on_select: OnSelect = unsafe { core::mem::transmute::<usize, OnSelect>(e.user) };
    let selected = Selected {
        id: MenuId {
            id: e.id,
            game: e.game,
        },
        menu: e.menu,
        base: e.image_base,
        // SAFETY: the shared table lives for the process.
        registry: unsafe { &*e.registry },
    };
    let _ = catch_unwind(AssertUnwindSafe(|| on_select(&selected)));
}

/// The selected row of `list`: `(id, flags)`; `None` without a row.
pub(crate) fn selected(ops: &dyn GameOps, layout: &Layout, list: usize) -> Option<(u32, u32)> {
    let count = ops.read_u32(list + layout.count as usize)?;
    let cursor = ops.read_u32(list + layout.cursor as usize)?;
    if count == 0 || count as usize > ROWS || cursor >= count {
        return None;
    }
    let row = cursor as usize * 4;
    Some((
        ops.read_u32(list + layout.ids as usize + row)?,
        ops.read_u32(list + layout.flags as usize + row)?,
    ))
}

static EMPTY: [u8; 1] = [0];

/// Show the help text of entry `id` (empty when it was removed).
fn show_help(owner: &Owner, ops: &dyn GameOps, id: u32) {
    let text = {
        let table = owner.registry.lock();
        table.find(id).map(|r| r.help.as_ptr())
    };
    if owner.profile.help_clear_first {
        ops.set_help(EMPTY.as_ptr());
    }
    ops.set_help(text.unwrap_or(EMPTY.as_ptr()));
}

/// The append hook, before the original cursor call: add every live entry
/// that fits.
pub(crate) fn append_rows(owner: &Owner, ops: &dyn GameOps, list: usize) {
    let layout = &owner.profile.layout;
    let mut rows = [(0u32, [0u8; registry::LABEL_BYTES]); registry::ENTRIES];
    let mut n = 0;
    {
        let table = owner.registry.lock();
        for r in table.live() {
            rows[n] = (r.id, r.label);
            n += 1;
        }
    }
    for (id, label) in &rows[..n] {
        let Some(count) = ops.read_u32(list + layout.count as usize) else {
            return;
        };
        if count as usize >= ROWS {
            if let Some(host) = owner.host {
                host.warn(format_args!(
                    "menu: the list is full ({count} rows); entry {id:#x} and later ones not shown"
                ));
            }
            return;
        }
        ops.add_item(list, label.as_ptr(), *id);
    }
}

/// The decide hook: `true` when a mod entry was answered (the original call
/// must not run), `false` for the game's own commands.
pub(crate) fn decide(owner: &Owner, ops: &dyn GameOps, menu: usize) -> bool {
    let layout = &owner.profile.layout;
    if let Some((at, open)) = layout.decide_gate {
        match ops.read_u32(menu + at as usize) {
            Some(v) if v as u8 == open => {}
            _ => return false,
        }
    }
    let Some(list) = ops.read_u32(menu + layout.active_list as usize) else {
        return false;
    };
    let Some((id, flags)) = selected(ops, layout, list as usize) else {
        return false;
    };
    if !is_mod_id(id) {
        return false;
    }
    if flags & 2 != 0 {
        return true;
    }
    let target = owner.registry.lock().find(id).map(|r| (r.dispatch, r.user));
    if let Some((dispatch, user)) = target {
        let event = Event {
            size: size_of::<Event>() as u32,
            id,
            game: owner.profile.game,
            menu,
            image_base: owner.base,
            registry: owner.registry,
            user,
        };
        // SAFETY: `dispatch` is a pinned unit's `DispatchFn` (records are
        // written only by `add`).
        unsafe { core::mem::transmute::<usize, DispatchFn>(dispatch)(&event) };
    }
    show_help(owner, ops, id);
    true
}

/// The help hook: `true` when a mod entry's text was shown.
pub(crate) fn help(owner: &Owner, ops: &dyn GameOps, menu: usize) -> bool {
    let layout = &owner.profile.layout;
    let read = |at: u32| ops.read_u32(menu + at as usize);
    if let Some((object, field)) = layout.help_substate {
        match read(object).and_then(|o| ops.read_u32(o as usize + field as usize)) {
            Some(u32::MAX) => {}
            _ => return false,
        }
    }
    if let Some(options) = layout.option_list {
        match (read(layout.active_list), read(options)) {
            (Some(a), Some(o)) if a != o => {}
            _ => return false,
        }
    }
    let Some(list) = read(layout.command_list) else {
        return false;
    };
    match selected(ops, layout, list as usize) {
        Some((id, _)) if is_mod_id(id) => {
            show_help(owner, ops, id);
            true
        }
        _ => false,
    }
}

#[cfg(test)]
#[path = "menu_tests.rs"]
mod tests;
