//! [`FakeDatalog`]: an in-memory FINAL FANTASY XIII Datalog for host tests.
use super::{FakeHost, FakeImage, FakeMemory};
use crate::abi::GAME_XIII;
use crate::datalog::profiles::{self, Profile, call, save};
use crate::datalog::registry::{self, Answer, PageKey, Section};
use crate::datalog::{self, Owner, Process};
use crate::image::{Code, Image};
use crate::menu::profiles::call_bytes;
use crate::shared::SectionError;
use crate::sites::Memory;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// The fake SaveProgress address (never dereferenced).
pub const SAVE: usize = 0x5000_0000;
/// Bytes of the fake SaveProgress.
pub const SAVE_BYTES: usize = 0x200;
/// The first fake unit's module base.
pub const UNIT_A: usize = 0x1000_0000;
/// A second fake unit's module base.
pub const UNIT_B: usize = 0x2000_0000;
/// The retail category order (`0114b9b8`).
pub const RETAIL_ORDER: [u32; 13] = [7, 6, 4, 0, 1, 2, 3, 5, 10, 12, 13, 11, 14];

/// One `auto_clip` record of the fake game data.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FakeRecord {
    /// The record name.
    pub name: String,
    /// Its category.
    pub category: u32,
    /// Its clip index.
    pub clip: u32,
    /// Body pages with a text (`$<name>p0` …).
    pub pages: u32,
}

/// One row of the category list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Row {
    /// The category.
    pub category: u32,
    /// Its NEW badge.
    pub new: bool,
}

/// What the fake process saw.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FakeDatalogLog {
    /// "Datalog updated" notices posted.
    pub notices: usize,
    /// Times a unit was pinned.
    pub pins: usize,
    /// Calls that reached the game's own code, by redirect index.
    pub retail: Vec<usize>,
    /// Calls the SDK answered, by redirect index.
    pub sdk: Vec<usize>,
}

struct Inner {
    profile: &'static Profile,
    code: FakeImage,
    memory: FakeMemory,
    section: &'static Section,
    module: Cell<usize>,
    owner: Cell<Option<Owner>>,
    save: RefCell<[u8; SAVE_BYTES]>,
    debug: Cell<bool>,
    records: RefCell<Vec<FakeRecord>>,
    log: RefCell<FakeDatalogLog>,
    fail_pin: Cell<bool>,
    fail_section: Cell<bool>,
}

/// A fake XIII process for [`crate::datalog`]: a sparse main image with the
/// profile's retail bytes at every verified site and patch, a fake
/// SaveProgress (the open, read and command masks), fake `auto_clip`
/// records and their body texts, and the Datalog's code paths written
/// after the retail functions (category list, entry list, entry pages,
/// script natives, pause menu NEW). Each path follows the image's bytes:
/// a patched call reaches the SDK's decision, a retail one the fake retail
/// function. While it lives it is this thread's process, so
/// [`datalog::Book::open_in`] registers into it.
///
/// ```
/// use crystalworkshop_ext_sdk::datalog::{Book, Category, Entry};
/// use crystalworkshop_ext_sdk::testing::FakeDatalog;
/// static ENTRIES: [Entry; 1] = [Entry { record: "atc_1050", category: Category::Retail(5), clip: 14, pages: 3 }];
/// static BOOK: Book = Book::new("doc.unit", &ENTRIES);
/// let game = FakeDatalog::new();
/// game.add_record("atc_1050", 5, 14, 3);
/// game.open_book(&BOOK).unwrap();
/// let before = game.save_bytes();
/// assert_eq!(game.script_set("atc_1050#2", true), 1);
/// assert_eq!(game.read_entry("atc_1050"), ["$atc_1050p1"]);
/// assert_eq!(game.save_bytes(), before);
/// ```
pub struct FakeDatalog {
    inner: Rc<Inner>,
    host: FakeHost,
}

impl Default for FakeDatalog {
    fn default() -> Self {
        Self::new()
    }
}

impl FakeDatalog {
    /// A fresh XIII process (a new fake host, an empty shared section).
    pub fn new() -> FakeDatalog {
        let host = FakeHost::new(GAME_XIII);
        let profile = profiles::profile(GAME_XIII).expect("the XIII profile");
        let code = FakeImage::with(&[profile.sites]);
        let image = Self::image_of();
        for p in profile.pointers {
            code.put(p.rva, p.prefix);
            code.put(
                p.rva + p.prefix.len() as u32,
                &(image.address(p.target) as u32).to_le_bytes(),
            );
        }
        for c in &profile.calls {
            code.put(c.rva, &c.retail());
        }
        code.put(
            profile.order.rva,
            &(image.address(profile.order.target) as u32).to_le_bytes(),
        );
        for (k, cat) in RETAIL_ORDER.iter().enumerate() {
            code.put(profile.order.target + 4 * k as u32, &cat.to_le_bytes());
        }
        for b in &profile.bytes {
            code.put(b.rva, &[b.retail]);
        }
        let inner = Rc::new(Inner {
            profile,
            code,
            memory: FakeMemory::default(),
            section: Box::leak(Box::new(Section::new())),
            module: Cell::new(UNIT_A),
            owner: Cell::new(None),
            save: RefCell::new([0; SAVE_BYTES]),
            debug: Cell::new(false),
            records: RefCell::new(Vec::new()),
            log: RefCell::new(FakeDatalogLog::default()),
            fail_pin: Cell::new(false),
            fail_section: Cell::new(false),
        });
        datalog::set_test_process(inner.clone());
        FakeDatalog { inner, host }
    }

    fn image_of() -> Image {
        Image {
            base: 0x40_0000,
            size: 0x251_9000,
        }
    }

    /// The fake host (its context runs `init`).
    pub fn host(&self) -> &FakeHost {
        &self.host
    }

    /// The fake main image (to put foreign bytes at a site).
    pub fn code(&self) -> &FakeImage {
        &self.inner.code
    }

    /// The shared section.
    pub fn section(&self) -> &'static Section {
        self.inner.section
    }

    /// Make the next registering unit `module` (its redirects differ).
    pub fn set_module(&self, module: usize) {
        self.inner.module.set(module);
    }

    /// Make pinning fail (or work again).
    pub fn fail_pin(&self, fail: bool) {
        self.inner.fail_pin.set(fail);
    }

    /// Make the shared section unusable (or usable again).
    pub fn fail_section(&self, fail: bool) {
        self.inner.fail_section.set(fail);
    }

    /// Turn the debug global `0282b1f8` on or off.
    pub fn set_debug(&self, on: bool) {
        self.inner.debug.set(on);
    }

    /// What the process saw.
    pub fn log(&self) -> FakeDatalogLog {
        self.inner.log.borrow().clone()
    }

    /// Add an `auto_clip` record with `pages` body texts.
    pub fn add_record(&self, name: &str, category: u32, clip: u32, pages: u32) {
        self.inner.records.borrow_mut().push(FakeRecord {
            name: name.to_string(),
            category,
            clip,
            pages,
        });
    }

    /// Run `init` for `book` with a per-save store of 10 slots; the result.
    pub fn open_book(
        &self,
        book: &'static datalog::Book,
    ) -> Result<datalog::Opened, datalog::DatalogError> {
        fn log(_: u32, _: &str) {}
        fn on_save(_: &crate::abi::SaveEvent) -> i32 {
            0
        }
        let opening = crate::per_save::Opening {
            tag: crate::log::Tag::new("fake", "1.0.0"),
            log,
            on_save,
            default_slots: 10,
            subject: "entries",
            plural: true,
        };
        let mut out = Err(datalog::DatalogError::NotOpen);
        // SAFETY: a complete fake context.
        let rc = unsafe {
            crate::unit::run_init(self.host.context(), |init| {
                out = book.open_in(init, &opening);
                Ok(())
            })
        };
        assert_eq!(rc, 0);
        out
    }

    // ---- the fake SaveProgress -------------------------------------------

    /// The SaveProgress bytes (to prove no save write).
    pub fn save_bytes(&self) -> Vec<u8> {
        self.inner.save.borrow().to_vec()
    }

    fn bit(&self, offset: usize, bit: u32) -> bool {
        let s = self.inner.save.borrow();
        s[offset + (bit / 8) as usize] & (1 << (bit % 8)) != 0
    }

    fn set_bit(&self, offset: usize, bit: u32, on: bool) {
        let mut s = self.inner.save.borrow_mut();
        let b = &mut s[offset + (bit / 8) as usize];
        if on {
            *b |= 1 << (bit % 8);
        } else {
            *b &= !(1 << (bit % 8));
        }
    }

    /// Set a retail save bit: `mask` is [`save::OPEN`], [`save::READ`] or
    /// [`save::EXISTS`] (normalized as the game does).
    pub fn seed(&self, mask: usize, category: u32, clip: u32, on: bool) {
        let (c, i) = registry::normalize(category, clip);
        self.set_bit(mask + c as usize * save::GROUP, i, on);
    }

    /// Unlock the game's Datalog menu command (save `+0x2c` bit 8).
    pub fn unlock_command(&self) {
        self.set_bit(save::COMMANDS, 8, true);
    }

    fn any64(&self, offset: usize) -> bool {
        self.inner.save.borrow()[offset..offset + 8]
            .iter()
            .any(|&b| b != 0)
    }

    // ---- routing ----------------------------------------------------------

    /// Whether call `i` reaches the SDK: its bytes are the owner's
    /// redirect (`false`: retail). Panics on anything else.
    fn routed(&self, i: usize) -> bool {
        let c = self.inner.profile.calls[i];
        let found = self.inner.code.get(c.rva, 5);
        if found == c.retail() {
            self.inner.log.borrow_mut().retail.push(i);
            return false;
        }
        let detour = self.inner.section.lock().detours[i];
        let ours = call_bytes(Self::image_of().address(c.rva) as u32, detour as u32);
        assert_eq!(
            found, ours,
            "{} holds neither retail nor the owner's call",
            c.name
        );
        self.inner.log.borrow_mut().sdk.push(i);
        true
    }

    // ---- the retail functions ---------------------------------------------

    fn retail_is_open(&self, category: u32, clip: u32) -> bool {
        let (c, i) = registry::normalize(category, clip);
        let base = if self.inner.debug.get() {
            save::EXISTS
        } else {
            save::OPEN
        };
        self.bit(base + c as usize * save::GROUP, i)
    }

    fn retail_set_open(&self, category: u32, clip: u32, open: bool) -> u32 {
        let (c, i) = registry::normalize(category, clip);
        if open {
            self.set_bit(save::COMMANDS, 8, true);
        }
        let at = save::OPEN + c as usize * save::GROUP;
        let was = self.bit(at, i);
        self.set_bit(at, i, open);
        u32::from(!was && open)
    }

    fn retail_has_new(&self, category: u32) -> bool {
        let base = if self.inner.debug.get() {
            save::EXISTS
        } else {
            save::OPEN
        };
        let open = base + category as usize * save::GROUP;
        let read = save::READ + category as usize * save::GROUP;
        let s = *self.inner.save.borrow();
        let any = (0..8).any(|k| {
            s.get(open + k).copied().unwrap_or(0) & !s.get(read + k).copied().unwrap_or(0) != 0
        });
        // The 7 → 8 recursion is a direct call: never redirected.
        any || (category == 7 && self.retail_has_new(8))
    }

    fn record(&self, name: &str) -> Option<FakeRecord> {
        self.inner
            .records
            .borrow()
            .iter()
            .find(|r| r.name == name)
            .cloned()
    }

    fn lookup(&self, name: &[u8; 16]) -> Option<(u32, u32)> {
        let name = crate::ui::name_bytes(name);
        self.inner
            .records
            .borrow()
            .iter()
            .find(|r| r.name.as_bytes() == name)
            .map(|r| (r.category, r.clip))
    }

    // ---- the redirected calls ---------------------------------------------

    fn owner(&self) -> Owner {
        self.inner
            .owner
            .get()
            .expect("an owner adopted the patches")
    }

    fn is_open(&self, i: usize, category: u32, clip: u32) -> bool {
        if self.routed(i)
            && let Some(open) = self.owner().table.lock().is_open(category, clip)
        {
            return open;
        }
        self.retail_is_open(category, clip)
    }

    fn open_write(&self, category: u32, clip: u32, open: bool) -> u32 {
        if self.routed(call::OPEN_WRITE)
            && let Some(answer) = self.owner().table.lock().open_write(category, clip, open)
        {
            return answer;
        }
        self.retail_set_open(category, clip, open)
    }

    fn read_write(&self, i: usize, category: u32, clip: u32) {
        let (c, idx) = registry::normalize(category, clip);
        let bits = SAVE + save::READ + c as usize * save::GROUP;
        if self.routed(i) && self.owner().table.lock().read_write(SAVE, bits, idx, 1) {
            return;
        }
        self.set_bit(bits - SAVE, idx, true);
    }

    fn answer(&self, answer: Answer, retail: impl FnOnce() -> bool) -> bool {
        match answer {
            Answer::Is(b) => b,
            Answer::OrRetail(true) => true,
            Answer::OrRetail(false) | Answer::Retail => retail(),
        }
    }

    fn row_visible(&self, category: u32) -> bool {
        let debug = self.inner.debug.get();
        let (i, base) = if debug {
            (call::ROW_VISIBLE_DEBUG, save::EXISTS)
        } else {
            (call::ROW_VISIBLE, save::OPEN)
        };
        let offset = base + category as usize * save::GROUP;
        if self.routed(i) {
            let o = self.owner();
            let host = o.host;
            datalog::resolve_once(o.table, &|n| self.lookup(n), host.as_ref());
            let answer = o.table.lock().row(SAVE, SAVE + offset, base);
            return self.answer(answer, || self.any64(offset));
        }
        self.any64(offset)
    }

    fn category_new(&self, i: usize, category: u32) -> bool {
        if self.routed(i) {
            let answer = self.owner().table.lock().category_new(category);
            return self.answer(answer, || self.retail_has_new(category));
        }
        self.retail_has_new(category)
    }

    fn page_key(&self, i: usize, record: &FakeRecord, page: u32) -> String {
        let key = |page: u32| {
            let mut key = format!("${}p0", record.name).into_bytes();
            let last = key.len() - 1;
            key[last] = key[last].wrapping_add((page.max(1) - 1) as u8);
            String::from_utf8_lossy(&key).into_owned()
        };
        if self.routed(i) {
            match self
                .owner()
                .table
                .lock()
                .page_key(record.category, record.clip, page)
            {
                PageKey::Page(p) => return key(p),
                PageKey::Missing => {
                    return String::from_utf8_lossy(
                        &registry::NO_PAGE[..registry::NO_PAGE.len() - 1],
                    )
                    .into_owned();
                }
                PageKey::Retail => {}
            }
        }
        key(page)
    }

    fn text_exists(&self, record: &FakeRecord, key: &str) -> bool {
        (0..record.pages).any(|k| key == format!("${}p{k}", record.name))
    }

    // ---- the game's flows -------------------------------------------------

    /// The Datalog's category list (`AutoClipCategoryMenu_Ctor`): its rows
    /// in order, through the order operand, the loop bound and the skip of
    /// 9 the image holds. Enemy Intel (14) has no rows in the fake.
    pub fn open_datalog(&self) -> Vec<Row> {
        let p = self.inner.profile;
        let operand = u32::from_le_bytes(self.inner.code.get(p.order.rva, 4).try_into().unwrap());
        let ours = self.inner.section.lock().order_at as u32;
        let count = self.inner.code.get(p.bytes[0].rva, 1)[0] as u32;
        let skip = self.inner.code.get(p.bytes[1].rva, 1)[0] as u32;
        let mut rows = Vec::new();
        for k in 0..count {
            let category = if operand == ours && ours != 0 {
                self.inner.section.lock().order[k as usize]
            } else {
                let at = operand - Self::image_of().base as u32 + 4 * k;
                u32::from_le_bytes(self.inner.code.get(at, 4).try_into().unwrap())
            };
            if category == 14 || category == skip {
                continue;
            }
            if self.row_visible(category) {
                let new = self.category_new(call::CATEGORY_NEW_BUILD, category);
                rows.push(Row { category, new });
            }
        }
        rows
    }

    /// `AutoClipCategoryMenu_RefreshNewBadges` over `rows`: rows whose
    /// category reaches the image's bound keep their badge.
    pub fn refresh(&self, rows: &[Row]) -> Vec<Row> {
        let bound = self.inner.code.get(self.inner.profile.bytes[2].rva, 1)[0] as i8 as i32;
        rows.iter()
            .map(|r| {
                if r.category == 14 || r.category as i32 >= bound {
                    *r
                } else {
                    Row {
                        category: r.category,
                        new: self.category_new(call::CATEGORY_NEW_REFRESH, r.category),
                    }
                }
            })
            .collect()
    }

    /// The pause menu's Datalog NEW (`GuiMainMenu_Construct`).
    pub fn pause_new(&self) -> bool {
        let retail = || {
            (0..14u32)
                .filter(|&c| c != 9)
                .any(|c| self.category_new(call::CATEGORY_NEW_ANY, c))
        };
        if self.routed(call::PAUSE_NEW) && self.owner().table.lock().pause_new() {
            return true;
        }
        retail()
    }

    /// The entry list of `category`: each open record and its NEW badge
    /// (`AutoClip_CollectOpenClipsForCategory`, `SetupClipListItem`).
    pub fn entries(&self, category: u32) -> Vec<(String, bool)> {
        let records: Vec<FakeRecord> = self
            .inner
            .records
            .borrow()
            .iter()
            .filter(|r| r.category == category)
            .cloned()
            .collect();
        let mut out = Vec::new();
        for r in records {
            if !self.is_open(call::IS_OPEN_COLLECT, r.category, r.clip) {
                continue;
            }
            let (c, i) = registry::normalize(r.category, r.clip);
            let show = u32::from(!self.bit(save::READ + c as usize * save::GROUP, i));
            let show = if self.routed(call::ENTRY_NEW) {
                self.owner()
                    .table
                    .lock()
                    .entry_new(r.category, r.clip, show)
            } else {
                show
            };
            out.push((r.name.clone(), show != 0));
        }
        out
    }

    /// Open entry `name`'s pages (`SetAutoClipReadBit`, then the page loop
    /// 1..16 that stops at the first key without a text); the keys shown.
    pub fn read_entry(&self, name: &str) -> Vec<String> {
        let record = self.record(name).expect("a fake record");
        self.read_write(call::READ_DETAIL, record.category, record.clip);
        let first = self.page_key(call::PAGE_KEY_BODY, &record, 1);
        let mut keys = Vec::new();
        for page in 1..=16 {
            let key = self.page_key(call::PAGE_KEY_DETAIL, &record, page);
            if !self.text_exists(&record, &key) {
                break;
            }
            keys.push(key);
        }
        assert!(
            keys.is_empty() || keys[0] == first,
            "the body text is page 1"
        );
        keys
    }

    /// `AutoClipMenu_OpenClipMarkViewed`: with a list item showing NEW the
    /// first read write, else (no item) the second, guarded by the read bit.
    pub fn mark_viewed(&self, name: &str, item_new: bool) {
        let r = self.record(name).expect("a fake record");
        if item_new {
            self.read_write(call::READ_MARK_NEW, r.category, r.clip);
            return;
        }
        let (c, i) = registry::normalize(r.category, r.clip);
        if !self.bit(save::READ + c as usize * save::GROUP, i) {
            self.read_write(call::READ_MARK_LIST, r.category, r.clip);
        }
    }

    fn notice(&self, result: u32) {
        if result != 0 && self.bit(save::COMMANDS, 8) {
            self.inner.log.borrow_mut().notices += 1;
        }
    }

    /// `White.setAutoClipOpenFlagById(name, open)`; its result (the notice
    /// is posted as the native does).
    pub fn script_set(&self, name: &str, open: bool) -> u32 {
        let name16 = crate::ui::name16(name.as_bytes());
        let routed = self.routed(call::SET_BY_NAME);
        let sdk = routed
            .then(|| {
                self.owner()
                    .table
                    .lock()
                    .set_by_name(crate::ui::name_bytes(&name16), open)
            })
            .flatten();
        let result = sdk.unwrap_or_else(|| match self.lookup(&name16) {
            Some((c, i)) => self.open_write(c, i, open),
            None => 0,
        });
        self.notice(result);
        result
    }

    /// `White.setAutoClipOpenFlag(cat, idx, open)`; its result.
    pub fn script_set_pair(&self, category: u32, clip: u32, open: bool) -> u32 {
        let result = self.open_write(category, clip, open);
        self.notice(result);
        result
    }

    /// `White.getAutoClipOpenFlagById(name)`.
    pub fn script_get(&self, name: &str) -> u32 {
        let name16 = crate::ui::name16(name.as_bytes());
        if self.routed(call::GET_BY_NAME)
            && let Some(answer) = self
                .owner()
                .table
                .lock()
                .get_by_name(crate::ui::name_bytes(&name16))
        {
            return answer;
        }
        match self.lookup(&name16) {
            Some((c, i)) => u32::from(self.is_open(call::IS_OPEN_LOCKED, c, i)),
            None => 0,
        }
    }

    /// Whether every patch site is retail again (nothing written).
    pub fn retail(&self) -> bool {
        self.retail_except(u32::MAX)
    }

    /// Whether every patch site but the one at `rva` holds retail bytes.
    pub fn retail_except(&self, rva: u32) -> bool {
        datalog::patches(self.inner.profile, Self::image_of(), &[1; call::COUNT], 0)
            .iter()
            .filter(|(_, (at, _, _))| *at != rva)
            .all(|(_, (at, _, old))| self.inner.code.get(*at, old.len()) == *old)
    }
}

impl Drop for FakeDatalog {
    fn drop(&mut self) {
        datalog::clear_test_process(Rc::as_ptr(&self.inner) as *const ());
    }
}

impl Process for Inner {
    fn read(&self, _: Image, rva: u32, out: &mut [u8]) -> bool {
        self.code.read(rva, out)
    }

    fn write(&self, _: Image, rva: u32, bytes: &[u8]) -> bool {
        self.code.write(rva, bytes)
    }

    fn memory(&self) -> &dyn Memory {
        &self.memory
    }

    fn section(&self, _: u32) -> Result<&'static Section, SectionError> {
        if self.fail_section.get() {
            return Err(SectionError::Section);
        }
        Ok(self.section)
    }

    fn module(&self) -> usize {
        self.module.get()
    }

    fn detours(&self) -> [usize; call::COUNT] {
        core::array::from_fn(|i| self.module.get() + 0x100 + 0x10 * i)
    }

    fn pin(&self) -> bool {
        self.log.borrow_mut().pins += 1;
        !self.fail_pin.get()
    }

    fn adopt(&self, owner: Owner) {
        self.owner.set(Some(owner));
    }

    fn notice(&self, _: Image) -> bool {
        let s = self.save.borrow();
        if s[save::COMMANDS + 1] & 1 == 0 {
            return false;
        }
        drop(s);
        self.log.borrow_mut().notices += 1;
        true
    }
}
