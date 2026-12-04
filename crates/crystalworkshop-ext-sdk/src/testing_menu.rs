//! [`FakeGame`]: an in-memory game for main-menu tests.
use super::{FakeHost, FakeMemory};
use crate::image::Image;
use crate::menu::profiles::{self, Profile};
use crate::menu::registry::{Registry, RegistryError};
use crate::menu::{self, GameOps, Owner, Platform};
use crate::sites::Memory;
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::ffi::{CStr, c_char};
use std::rc::Rc;

/// The fake image's load address.
pub const GAME_BASE: usize = 0x40_0000;
/// The fake image's size (covers every profiled site).
pub const GAME_SIZE: usize = 0x0520_0000;

const MENU: usize = 0x1000_0000;
const COMMANDS: usize = 0x2000_0000;
const OPTIONS: usize = 0x3000_0000;
const SUBSTATE: usize = 0x4000_0000;
const OBJECT_BYTES: usize = 0x800;

/// What the fake game saw.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FakeGameLog {
    /// Rows added through the game's add function (the mod rows): label, ID.
    pub added: Vec<(String, u32)>,
    /// Help texts set through the game's help setter.
    pub help: Vec<String>,
    /// Notice windows opened.
    pub messages: Vec<String>,
    /// Command IDs that reached the game's own decide, which marks the
    /// command as seen in the save's progress data.
    pub save_writes: Vec<u32>,
    /// Times the game's own help method ran.
    pub retail_help: usize,
    /// Times the game's own cursor call ran.
    pub cursor_calls: usize,
    /// Patch writes into the image.
    pub writes: usize,
    /// Times a unit was pinned.
    pub pins: usize,
}

struct Inner {
    profile: &'static Profile,
    image: RefCell<BTreeMap<u32, u8>>,
    memory: FakeMemory,
    registry: &'static Registry,
    module: Cell<usize>,
    owner: Cell<Option<Owner>>,
    objects: RefCell<BTreeMap<usize, Vec<u8>>>,
    log: RefCell<FakeGameLog>,
    fail_write: Cell<Option<usize>>,
    fail_pin: Cell<bool>,
    fail_registry: Cell<bool>,
}

/// A fake game process for [`crate::menu`]: a sparse main image holding the
/// profile's retail bytes at every verified site, a menu object with its
/// lists, a fresh shared table, and the game functions the hooks call,
/// recording into a [`FakeGameLog`]. While it lives it is this thread's
/// platform, so `menu::add_main_entry` registers into it; it drives the
/// patched sites the way the game would.
///
/// ```
/// use crystalworkshop_ext_sdk::{abi, host::Host, menu::{self, Entry, Selected}, testing::FakeGame};
/// fn hello(s: &Selected) { s.show_message("Hello!").unwrap(); }
/// let game = FakeGame::new(abi::GAME_XIII);
/// let fake = game.host();
/// let host = unsafe { Host::from_raw(fake.context()) }.unwrap();
/// let id = menu::add_main_entry(&host, &Entry { label: "Hello", help: "Says hello.", on_select: hello }).unwrap();
/// assert_eq!(game.open_menu(10).last(), Some(&id.value()));
/// game.select(10);
/// game.decide();
/// assert_eq!(game.log().messages, ["Hello!"]);
/// assert!(game.log().save_writes.is_empty());
/// ```
pub struct FakeGame {
    inner: Rc<Inner>,
}

fn le(at: &mut BTreeMap<u32, u8>, rva: u32, bytes: &[u8]) {
    for (i, b) in bytes.iter().enumerate() {
        at.insert(rva + i as u32, *b);
    }
}

impl FakeGame {
    /// A fake `game` (panics without a profile), with no foreign code.
    pub fn new(game: u32) -> FakeGame {
        Self::with_memory(game, FakeMemory::default())
    }

    /// As [`FakeGame::new`], with `memory` for the site policy (foreign
    /// entry detours at the called functions).
    pub fn with_memory(game: u32, memory: FakeMemory) -> FakeGame {
        let profile = profiles::for_game(game).expect("a profiled game");
        let image = Image {
            base: GAME_BASE,
            size: GAME_SIZE,
        };
        let mut bytes = BTreeMap::new();
        for site in profile.sites {
            le(&mut bytes, site.rva, site.bytes);
        }
        for p in profile.pointers {
            le(&mut bytes, p.rva, p.prefix);
            let address = (image.address(p.target) as u32).to_le_bytes();
            le(&mut bytes, p.rva + p.prefix.len() as u32, &address);
        }
        for call in [profile.append, profile.decide] {
            le(&mut bytes, call.rva, &call.retail());
        }
        let slot = (image.address(profile.help.target) as u32).to_le_bytes();
        le(&mut bytes, profile.help.rva, &slot);
        let objects: BTreeMap<usize, Vec<u8>> = [MENU, COMMANDS, OPTIONS, SUBSTATE]
            .into_iter()
            .map(|a| (a, vec![0u8; OBJECT_BYTES]))
            .collect();
        let inner = Rc::new(Inner {
            profile,
            image: RefCell::new(bytes),
            memory,
            registry: Box::leak(Box::new(Registry::new())),
            module: Cell::new(1),
            owner: Cell::new(None),
            objects: RefCell::new(objects),
            log: RefCell::new(FakeGameLog::default()),
            fail_write: Cell::new(None),
            fail_pin: Cell::new(false),
            fail_registry: Cell::new(false),
        });
        let game = FakeGame { inner };
        let l = profile.layout;
        game.put(MENU + l.command_list as usize, COMMANDS as u32);
        game.put(MENU + l.active_list as usize, COMMANDS as u32);
        if let Some(options) = l.option_list {
            game.put(MENU + options as usize, OPTIONS as u32);
        }
        if let Some((object, field)) = l.help_substate {
            game.put(MENU + object as usize, SUBSTATE as u32);
            game.put(SUBSTATE + field as usize, u32::MAX);
        }
        game.set_gate(true);
        game.put(COMMANDS + l.cursor as usize, u32::MAX);
        menu::set_test_platform(game.inner.clone());
        game
    }

    /// A fake host for this game: image [`GAME_BASE`] + [`GAME_SIZE`].
    pub fn host(&self) -> FakeHost {
        let mut host = FakeHost::new(self.inner.profile.game);
        let context = host.context_mut();
        context.game_base = GAME_BASE;
        context.game_size = GAME_SIZE;
        host
    }

    /// The profile.
    pub fn profile(&self) -> &'static Profile {
        self.inner.profile
    }

    /// The shared table.
    pub fn registry(&self) -> &'static Registry {
        self.inner.registry
    }

    /// Later calls come from unit `module` (another mod DLL; the first is 1).
    pub fn as_module(&self, module: usize) {
        self.inner.module.set(module);
    }

    /// The image bytes at `rva`.
    pub fn bytes(&self, rva: u32, len: usize) -> Vec<u8> {
        let image = self.inner.image.borrow();
        (0..len as u32)
            .map(|i| *image.get(&(rva + i)).unwrap_or(&0))
            .collect()
    }

    /// Overwrite image bytes (another build, another mod's patch).
    pub fn poke(&self, rva: u32, bytes: &[u8]) {
        le(&mut self.inner.image.borrow_mut(), rva, bytes);
    }

    /// Make the `n`-th later patch write (0-based) fail, or none.
    pub fn fail_write(&self, n: Option<usize>) {
        self.inner.fail_write.set(n);
    }

    /// Make pinning fail.
    pub fn fail_pin(&self, fail: bool) {
        self.inner.fail_pin.set(fail);
    }

    /// Make the shared table unavailable.
    pub fn fail_registry(&self, fail: bool) {
        self.inner.fail_registry.set(fail);
    }

    /// What the game saw so far.
    pub fn log(&self) -> FakeGameLog {
        self.inner.log.borrow().clone()
    }

    fn put(&self, at: usize, value: u32) {
        let mut objects = self.inner.objects.borrow_mut();
        let (base, bytes) = objects.range_mut(..=at).next_back().expect("a fake object");
        bytes[at - base..at - base + 4].copy_from_slice(&value.to_le_bytes());
    }

    fn get(&self, at: usize) -> u32 {
        GameOps::read_u32(&*self.inner, at).expect("a fake object")
    }

    fn call_target(&self, rva: u32) -> u32 {
        let b = self.bytes(rva, 5);
        assert_eq!(b[0], 0xe8, "a call at {rva:#x}");
        (GAME_BASE as u32 + rva + 5).wrapping_add(u32::from_le_bytes([b[1], b[2], b[3], b[4]]))
    }

    /// The owner, when the site at `rva` (a call, or `slot`) leads to its
    /// detour `index`; panics on anything but retail or the owner's patch.
    fn patched(&self, rva: u32, slot: bool, retail: u32, index: usize) -> Option<Owner> {
        let to = if slot {
            let b = self.bytes(rva, 4);
            u32::from_le_bytes([b[0], b[1], b[2], b[3]])
        } else {
            self.call_target(rva)
        };
        if to == GAME_BASE as u32 + retail {
            return None;
        }
        let detour = self.inner.registry.lock().detours[index] as u32;
        assert_eq!(to, detour, "the site at {rva:#x} leads to {to:#x}");
        Some(self.inner.owner.get().expect("the owner adopted its hooks"))
    }

    /// The game opens its main menu with `retail` rows of its own (IDs
    /// 0..retail): it adds them, then makes the append call. Returns the
    /// row IDs.
    pub fn open_menu(&self, retail: usize) -> Vec<u32> {
        let l = self.inner.profile.layout;
        self.put(COMMANDS + l.count as usize, 0);
        self.put(COMMANDS + l.cursor as usize, u32::MAX);
        for id in 0..retail as u32 {
            self.add_row(COMMANDS, id);
        }
        let p = self.inner.profile;
        if let Some(owner) = self.patched(p.append.rva, false, p.append.target, 0) {
            menu::append_rows(&owner, &*self.inner, COMMANDS);
        }
        self.inner.log.borrow_mut().cursor_calls += 1;
        self.put(COMMANDS + l.cursor as usize, 0);
        self.rows()
    }

    fn add_row(&self, list: usize, id: u32) {
        let l = self.inner.profile.layout;
        let count = self.get(list + l.count as usize) as usize;
        self.put(list + l.ids as usize + count * 4, id);
        self.put(list + l.flags as usize + count * 4, 0);
        self.put(list + l.count as usize, count as u32 + 1);
    }

    /// The IDs of the command list's rows.
    pub fn rows(&self) -> Vec<u32> {
        let l = self.inner.profile.layout;
        let count = self.get(COMMANDS + l.count as usize) as usize;
        (0..count)
            .map(|i| self.get(COMMANDS + l.ids as usize + i * 4))
            .collect()
    }

    /// Move the cursor to `row` (`None`: no row).
    pub fn select(&self, row: impl Into<Option<usize>>) {
        let cursor = row.into().map_or(u32::MAX, |r| r as u32);
        self.put(COMMANDS + self.inner.profile.layout.cursor as usize, cursor);
    }

    /// Disable `row` (the game's flag bit 1).
    pub fn disable(&self, row: usize) {
        let l = self.inner.profile.layout;
        self.put(COMMANDS + l.flags as usize + row * 4, 2);
    }

    /// Give the cursor to the sub-option list (or back to the commands).
    pub fn open_options(&self, open: bool) {
        let active = if open { OPTIONS } else { COMMANDS };
        self.put(
            MENU + self.inner.profile.layout.active_list as usize,
            active as u32,
        );
    }

    /// Start or end picking a character (games with that sub-state).
    pub fn pick_character(&self, picking: bool) {
        if let Some((_, field)) = self.inner.profile.layout.help_substate {
            self.put(
                SUBSTATE + field as usize,
                if picking { 0 } else { u32::MAX },
            );
        }
    }

    /// Open or close the decide gate (games with one).
    pub fn set_gate(&self, open: bool) {
        if let Some((at, value)) = self.inner.profile.layout.decide_gate {
            self.put(MENU + at as usize, if open { value.into() } else { 0 });
        }
    }

    /// The player confirms the selected row.
    pub fn decide(&self) {
        let p = self.inner.profile;
        let handled = match self.patched(p.decide.rva, false, p.decide.target, 1) {
            Some(owner) => menu::decide(&owner, &*self.inner, MENU),
            None => false,
        };
        if !handled {
            let list = self.get(MENU + p.layout.active_list as usize) as usize;
            if let Some((id, _)) = menu::selected(&*self.inner, &p.layout, list) {
                self.inner.log.borrow_mut().save_writes.push(id);
            }
        }
    }

    /// The menu refreshes its help line.
    pub fn update_help(&self) {
        let p = self.inner.profile;
        let handled = match self.patched(p.help.rva, true, p.help.target, 2) {
            Some(owner) => menu::help(&owner, &*self.inner, MENU),
            None => false,
        };
        if !handled {
            self.inner.log.borrow_mut().retail_help += 1;
        }
    }
}

impl Drop for FakeGame {
    fn drop(&mut self) {
        menu::clear_test_platform(Rc::as_ptr(&self.inner) as *const ());
    }
}

fn text(ptr: *const u8) -> String {
    // SAFETY: the menu passes NUL-terminated texts.
    unsafe { CStr::from_ptr(ptr as *const c_char) }
        .to_string_lossy()
        .into_owned()
}

impl GameOps for Inner {
    fn read_u32(&self, at: usize) -> Option<u32> {
        let objects = self.objects.borrow();
        let (base, bytes) = objects.range(..=at).next_back()?;
        let b = bytes.get(at - base..at - base + 4)?;
        Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn add_item(&self, list: usize, label: *const u8, id: u32) {
        let l = self.profile.layout;
        let count = self.read_u32(list + l.count as usize).unwrap_or(0) as usize;
        let mut objects = self.objects.borrow_mut();
        let bytes = objects.get_mut(&list).expect("a list");
        let ids = l.ids as usize + count * 4;
        bytes[ids..ids + 4].copy_from_slice(&id.to_le_bytes());
        let flags = l.flags as usize + count * 4;
        bytes[flags..flags + 4].fill(0);
        let c = l.count as usize;
        bytes[c..c + 4].copy_from_slice(&(count as u32 + 1).to_le_bytes());
        self.log.borrow_mut().added.push((text(label), id));
    }

    fn set_help(&self, help: *const u8) {
        self.log.borrow_mut().help.push(text(help));
    }
}

impl Platform for Inner {
    fn read(&self, image: Image, rva: u32, out: &mut [u8]) -> bool {
        if !image.contains(rva, out.len()) {
            return false;
        }
        let bytes = self.image.borrow();
        for (i, b) in out.iter_mut().enumerate() {
            *b = *bytes.get(&(rva + i as u32)).unwrap_or(&0);
        }
        true
    }

    fn write(&self, image: Image, rva: u32, bytes: &[u8]) -> bool {
        let n = {
            let mut log = self.log.borrow_mut();
            log.writes += 1;
            log.writes - 1
        };
        if self.fail_write.get() == Some(n) || !image.contains(rva, bytes.len()) {
            return false;
        }
        le(&mut self.image.borrow_mut(), rva, bytes);
        true
    }

    fn memory(&self) -> &dyn Memory {
        &self.memory
    }

    fn registry(&self, _game: u32) -> Result<&'static Registry, RegistryError> {
        if self.fail_registry.get() {
            return Err(RegistryError::Section);
        }
        Ok(self.registry)
    }

    fn module(&self) -> usize {
        self.module.get()
    }

    fn detours(&self, game: u32) -> [usize; 3] {
        let at = 0x7000_0000 + self.module.get() * 0x100 + game as usize * 0x10;
        [at, at + 1, at + 2]
    }

    fn pin(&self) -> bool {
        if self.fail_pin.get() {
            return false;
        }
        self.log.borrow_mut().pins += 1;
        true
    }

    fn adopt(&self, owner: Owner) {
        self.owner.set(Some(owner));
    }

    fn show_message(&self, _: &'static Profile, _: usize, _: usize, message: *const u8) {
        self.log.borrow_mut().messages.push(text(message));
    }
}
