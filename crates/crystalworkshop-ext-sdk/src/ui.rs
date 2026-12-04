//! The UI layer: window skins, banner skins and banners, served texts.
//!
//! A unit changes the look of the game's UI while it runs, without editing
//! any shared layout file, so retail windows and other mods keep theirs.
//! Every feature is a [`crate::hub`] point: the first unit that opens it
//! hooks the game function, every later unit registers behind it, and the
//! hub's rules apply (registration order; **the first answer wins**; when
//! nobody answers, the game's own look).
//!
//! * **Window skins** ([`on_window`], point `ui.window_open`). A message
//!   window is opened by name (a 16-byte Name16, *not* NUL-terminated at
//!   16 characters; a longer name is cut at 16). Before the window exists,
//!   the owner works out the resident layout the game will give it
//!   (gr_syswin2 when the GuiManager selects it, else gr103), asks the
//!   resolvers in registration order and paints the first [`Skin`] into
//!   the loaded layout. When no resolver answers, every part the layer
//!   painted gets its retail colours back.
//! * **Banner skins** ([`on_banner`], points `ui.mission_title` and
//!   `ui.sublocation_title`): the same for the mission title (gr_mission3)
//!   and the sub-location title card (gr_sublocation), by the banner's ZTR
//!   keys. Retail banners (scripts and the game's own area titles) keep
//!   their look. [`show_mission_title`] and [`show_sublocation_title`] show
//!   a banner from native code.
//! * **Served texts** ([`serve_texts`], point `ui.text_assign`, G7). A unit
//!   reserves a key prefix (`$` and at least five more bytes); any GUI text
//!   that asks for such a key gets the unit's text instead, converted to
//!   the game's font bytes.
//!
//! # Colours
//!
//! A part's colour is its four corner colours (`0xAARRGGBB`) in the shared
//! loaded resource (payload `+0x30..+0x3c`; nine-grid order TL, BL, TR,
//! BR). The game reads them at every draw, so a write changes every live
//! instance of the part at once: **colours are per layout, not per
//! window**, and the last window opened decides them.
//!
//! [`PartColours`] names a part by its retail fingerprint (kind, id,
//! texture, source rectangle and retail corners). The painter's verdicts:
//!
//! * the part is not the retail one → untouched (logged);
//! * corners are the skin's → nothing;
//! * corners are retail, or what the layer itself last wrote → written;
//! * anything else (another mod's colours) → **untouched** (logged).
//!
//! The painter remembers what it wrote, so it can always put retail back
//! and never overwrites colours it did not write. [`recolour`] derives a
//! skin's corners from retail ones (same alpha and relative brightness, a
//! new hue).
//!
//! ```no_run
//! use crystalworkshop_ext_sdk::hub::Unit;
//! use crystalworkshop_ext_sdk::image::Code;
//! use crystalworkshop_ext_sdk::sites::Memory;
//! use crystalworkshop_ext_sdk::ui::{self, Layout, PartColours, Skin, WindowOpen, name16, recolour};
//! use crystalworkshop_ext_sdk::unit::{Init, InitResult};
//!
//! const RETAIL: [u32; 4] = [0xdc00_1020, 0xdc20_6080, 0xff00_1020, 0xdc20_6080];
//! static TEAL: [PartColours; 1] = [PartColours::new(
//!     Layout::Gr103, 44, 2, name16(b"syswin_parts"), [0, 0, 64, 64],
//!     RETAIL, recolour(RETAIL, [129, 194, 188]),
//! )];
//! static SKIN: Skin = Skin::new(&TEAL);
//!
//! fn mine(open: &WindowOpen) -> Option<&'static Skin> {
//!     open.starts_with(b"$m_my_").then_some(&SKIN)
//! }
//!
//! fn start(init: &Init, code: &dyn Code, memory: &dyn Memory) -> InitResult {
//!     let host = init.host();
//!     let opened = ui::open(init, code, memory, &[ui::points::UI_WINDOW_OPEN])
//!         .and_then(|_| Unit::live(host.game()))
//!         .and_then(|unit| ui::on_window(&unit, mine));
//!     if let Err(why) = opened {
//!         host.warn(format_args!("my unit: windows keep their colours: {why}"));
//!     }
//!     Ok(())
//! }
//! ```
//!
//! On shutdown call [`close`]. Resolvers and providers run on the game's
//! threads, under no lock; keep them short, and never call back into the
//! game's text or window functions from them. A panic is caught and the
//! call gets the retail behaviour.
//!
//! # Hook order
//!
//! On XIII, Crux checks the prologue of `GuiResourceString::Assign` for its
//! Mod Settings menu *before* the early units run. The `ui.text_assign`
//! owner hooks Assign afterwards; any component that verifies Assign as a
//! retail `hook` site after that sees the owner's detour and fails closed.
//! Units that only call Assign list it as a `call` site, which accepts the
//! detour.
//!
//! XIII-2 and LIGHTNING RETURNS: [`profile`] has named slots for them but
//! no verified entries yet; [`open`] answers [`HubError::Unsupported`].
use crate::abi::level;
use crate::hooks::HookSpec;
use crate::host::Host;
use crate::hub::{HubError, Role, Unit};
use crate::image::Code;
use crate::log::{DEFAULT_LINE, line};
use crate::sites::{self, Memory};
use crate::unit::Init;
use core::ffi::{CStr, c_void};
use core::fmt;
use core::sync::atomic::{AtomicUsize, Ordering};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Mutex, MutexGuard};

#[path = "ui_profiles.rs"]
pub mod profiles;
pub use crate::hub::points;
pub use profiles::{Profile, profile};

/// The tag of the layer's log lines.
pub const TAG: &str = "crystalworkshop-ext-sdk ui";

/// A resident GUI layout, by its slot in the GuiManager's table.
#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    /// `gr103`: the message window frame (slot 2).
    Gr103 = 2,
    /// `gr_naviicon`: the navimap icons (slot 14).
    GrNaviicon = 14,
    /// `gr_sublocation`: the sub-location title card (slot 35).
    GrSublocation = 35,
    /// `gr_mission3`: the mission title banner (slot 37).
    GrMission3 = 37,
    /// `gr_syswin2`: the alternative message window frame (slot 40).
    GrSyswin2 = 40,
}

/// The two message window layouts (what a window open repaints).
pub const WINDOW_LAYOUTS: [Layout; 2] = [Layout::Gr103, Layout::GrSyswin2];

impl Layout {
    /// Every layout.
    pub const ALL: [Layout; 5] = [
        Layout::Gr103,
        Layout::GrNaviicon,
        Layout::GrSublocation,
        Layout::GrMission3,
        Layout::GrSyswin2,
    ];

    /// Its slot in the resident table.
    pub const fn slot(self) -> u32 {
        self as u32
    }

    /// Its GuiManager offset (`+0x864 + 4·slot`).
    pub const fn offset(self) -> usize {
        profiles::RESIDENT + 4 * self as usize
    }

    /// The layout of `slot`.
    pub fn from_slot(slot: u32) -> Option<Layout> {
        Layout::ALL.into_iter().find(|l| l.slot() == slot)
    }

    /// Its name in the resident archive.
    pub const fn name(self) -> &'static str {
        match self {
            Layout::Gr103 => "gr103",
            Layout::GrNaviicon => "gr_naviicon",
            Layout::GrSublocation => "gr_sublocation",
            Layout::GrMission3 => "gr_mission3",
            Layout::GrSyswin2 => "gr_syswin2",
        }
    }
}

/// `text` as a Name16: its first 16 bytes, zero-filled (usable in a `const`).
pub const fn name16(text: &[u8]) -> [u8; 16] {
    let mut out = [0u8; 16];
    let mut i = 0;
    while i < 16 && i < text.len() {
        out[i] = text[i];
        i += 1;
    }
    out
}

/// The bytes of a Name16 up to its first NUL (all 16 when there is none).
pub fn name_bytes(name: &[u8; 16]) -> &[u8] {
    let end = name.iter().position(|&b| b == 0).unwrap_or(16);
    &name[..end]
}

const fn value(colour: u32) -> u32 {
    let (r, g, b) = ((colour >> 16) & 0xff, (colour >> 8) & 0xff, colour & 0xff);
    let max = if r > g { r } else { g };
    if max > b { max } else { b }
}

const fn scale(channel: u8, v: u32, peak: u32) -> u32 {
    (channel as u32 * v + peak / 2) / peak
}

/// A part's corners with a new hue `rgb`: each corner keeps its alpha and
/// its brightness relative to the brightest corner of the part (the
/// brightest corner gets exactly `rgb`). All-black corners stay black.
pub const fn recolour(retail: [u32; 4], rgb: [u8; 3]) -> [u32; 4] {
    let mut peak = 0;
    let mut i = 0;
    while i < 4 {
        let v = value(retail[i]);
        if v > peak {
            peak = v;
        }
        i += 1;
    }
    if peak == 0 {
        return retail;
    }
    let mut out = retail;
    i = 0;
    while i < 4 {
        let v = value(retail[i]);
        out[i] = (retail[i] & 0xff00_0000)
            | (scale(rgb[0], v, peak) << 16)
            | (scale(rgb[1], v, peak) << 8)
            | scale(rgb[2], v, peak);
        i += 1;
    }
    out
}

/// What the painter reads of a loaded part (record `-0x10` kind, `-0x0c`
/// id; payload `+0x00` texture Name16, `+0x10` source rectangle, `+0x30`
/// corners).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Part {
    /// The part kind.
    pub kind: u32,
    /// The part (resource) id.
    pub id: u32,
    /// Its texture's Name16.
    pub texture: [u8; 16],
    /// Its source rectangle.
    pub src: [u32; 4],
    /// Its corner colours.
    pub corners: [u32; 4],
}

/// One part of a skin: the retail fingerprint and the skin's corners (C
/// ABI: the painter may be another unit's SDK copy).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PartColours {
    /// The [`Layout`] slot.
    pub layout: u32,
    /// The part id.
    pub part: u32,
    /// The retail part kind.
    pub kind: u32,
    /// The retail texture Name16.
    pub texture: [u8; 16],
    /// The retail source rectangle.
    pub src: [u32; 4],
    /// The retail corners.
    pub retail: [u32; 4],
    /// The skin's corners.
    pub colours: [u32; 4],
}

impl PartColours {
    /// A part of `layout`; usable in a `const`.
    pub const fn new(
        layout: Layout,
        part: u32,
        kind: u32,
        texture: [u8; 16],
        src: [u32; 4],
        retail: [u32; 4],
        colours: [u32; 4],
    ) -> PartColours {
        PartColours {
            layout: layout.slot(),
            part,
            kind,
            texture,
            src,
            retail,
            colours,
        }
    }

    /// Its layout (`None`: a slot this SDK does not know).
    pub fn layout(&self) -> Option<Layout> {
        Layout::from_slot(self.layout)
    }

    /// Whether `part` is this retail part (kind, id, texture, source).
    pub fn fits(&self, part: &Part) -> bool {
        part.kind == self.kind
            && part.id == self.part
            && part.texture == self.texture
            && part.src == self.src
    }
}

/// A set of part colours (C ABI: a count and a pointer to `'static` parts).
#[repr(C)]
#[derive(Debug)]
pub struct Skin {
    size: u32,
    count: u32,
    parts: *const PartColours,
}

// SAFETY: a skin points at `'static` immutable parts.
unsafe impl Sync for Skin {}
// SAFETY: as above.
unsafe impl Send for Skin {}

impl Skin {
    /// A skin of `parts`; usable in a `static`.
    pub const fn new(parts: &'static [PartColours]) -> Skin {
        Skin {
            size: size_of::<PartColours>() as u32,
            count: parts.len() as u32,
            parts: parts.as_ptr(),
        }
    }

    /// Its parts (none when the skin comes from an SDK with another
    /// part layout).
    pub fn parts(&self) -> &[PartColours] {
        if self.size as usize != size_of::<PartColours>() || self.parts.is_null() {
            return &[];
        }
        // SAFETY: built by `new` from a `'static` slice (in a pinned unit).
        unsafe { core::slice::from_raw_parts(self.parts, self.count as usize) }
    }
}

/// The loaded resident GUI resources (the live game, or a fake in tests:
/// [`crate::testing::FakeGui`]).
pub trait Gui {
    /// The YKD file data of `layout` (`None` while it is not loaded).
    fn file(&self, layout: Layout) -> Option<usize>;
    /// The payload of part `id` in `file` (the game's own lookup).
    fn find(&self, file: usize, id: u32) -> Option<usize>;
    /// The part at `payload`.
    fn part(&self, payload: usize) -> Part;
    /// Write the corners at `payload`.
    fn set_corners(&self, payload: usize, corners: [u32; 4]);
    /// Whether message windows take gr_syswin2 (else gr103).
    fn syswin2(&self) -> bool;
    /// A log line.
    fn log(&self, level: u32, line: &str);
}

/// Painted parts the painter remembers.
pub const PAINTED: usize = 64;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Painted {
    payload: usize,
    layout: u32,
    part: u32,
    retail: [u32; 4],
    written: [u32; 4],
}

/// What the layer wrote: the parts it painted, their retail corners and
/// what it wrote there.
#[derive(Debug)]
pub struct Painter(Mutex<[Painted; PAINTED]>);

impl Painter {
    /// A painter that wrote nothing.
    pub const fn new() -> Painter {
        Painter(Mutex::new(
            [Painted {
                payload: 0,
                layout: 0,
                part: 0,
                retail: [0; 4],
                written: [0; 4],
            }; PAINTED],
        ))
    }

    fn book(&self) -> MutexGuard<'_, [Painted; PAINTED]> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Parts painted now.
    pub fn len(&self) -> usize {
        self.book().iter().filter(|p| p.payload != 0).count()
    }

    /// Whether nothing is painted.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

impl Default for Painter {
    fn default() -> Self {
        Self::new()
    }
}

/// What one paint did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    /// Parts written with the skin's colours.
    pub written: u32,
    /// Parts that already had them.
    pub already: u32,
    /// Parts given their retail colours back.
    pub restored: u32,
    /// Parts left as they are: not retail, or another mod's colours.
    pub foreign: u32,
    /// Parts not loaded or not found (or no room to remember them).
    pub missing: u32,
}

fn note(gui: &dyn Gui, level: u32, layout: Layout, part: u32, what: &str) {
    let text = line::<DEFAULT_LINE>(format_args!("{TAG}: {} part {part}: {what}", layout.name()));
    gui.log(level, text.as_str());
}

/// Paint `skin` into the layouts of `scope` (`None`: no skin), then give
/// every other part the painter wrote in `scope` its retail colours back.
pub fn paint(gui: &dyn Gui, painter: &Painter, scope: &[Layout], skin: Option<&Skin>) -> Outcome {
    let mut out = Outcome::default();
    let mut book = painter.book();
    let mut kept = [0usize; PAINTED];
    let mut kept_n = 0;
    for p in skin.map_or(&[][..], Skin::parts) {
        let Some(layout) = p.layout().filter(|l| scope.contains(l)) else {
            continue;
        };
        let Some(payload) = gui.file(layout).and_then(|f| gui.find(f, p.part)) else {
            out.missing += 1;
            note(gui, level::DEBUG, layout, p.part, "not loaded");
            continue;
        };
        let part = gui.part(payload);
        if !p.fits(&part) {
            out.foreign += 1;
            note(
                gui,
                level::WARN,
                layout,
                p.part,
                "not the retail part, untouched",
            );
            continue;
        }
        let entry = book.iter().position(|e| e.payload == payload);
        if part.corners == p.colours {
            out.already += 1;
        } else if part.corners == p.retail || entry.is_some_and(|i| book[i].written == part.corners)
        {
            let Some(i) = entry.or_else(|| book.iter().position(|e| e.payload == 0)) else {
                out.missing += 1;
                note(
                    gui,
                    level::WARN,
                    layout,
                    p.part,
                    "no room to remember it, untouched",
                );
                continue;
            };
            gui.set_corners(payload, p.colours);
            book[i] = Painted {
                payload,
                layout: layout.slot(),
                part: p.part,
                retail: p.retail,
                written: p.colours,
            };
            out.written += 1;
        } else {
            out.foreign += 1;
            note(
                gui,
                level::WARN,
                layout,
                p.part,
                "changed by another mod, untouched",
            );
            continue;
        }
        if book.iter().any(|e| e.payload == payload) && kept_n < PAINTED {
            kept[kept_n] = payload;
            kept_n += 1;
        }
    }
    for e in book.iter_mut() {
        let Some(layout) = Layout::from_slot(e.layout).filter(|l| scope.contains(l)) else {
            continue;
        };
        if e.payload == 0 || kept[..kept_n].contains(&e.payload) {
            continue;
        }
        let current = gui.file(layout).and_then(|f| gui.find(f, e.part));
        if current == Some(e.payload) {
            let corners = gui.part(e.payload).corners;
            if corners == e.written {
                gui.set_corners(e.payload, e.retail);
                out.restored += 1;
            } else if corners != e.retail {
                out.foreign += 1;
                note(
                    gui,
                    level::WARN,
                    layout,
                    e.part,
                    "changed by another mod, left as it is",
                );
            }
        }
        *e = Painted::default();
    }
    out
}

/// Give every part `painter` wrote its retail colours back.
pub fn restore(gui: &dyn Gui, painter: &Painter) -> Outcome {
    paint(gui, painter, &Layout::ALL, None)
}

/// A message window about to open, as every window resolver receives it
/// (C ABI).
#[repr(C)]
#[derive(Debug)]
pub struct WindowOpen {
    size: u32,
    layout: u32,
    name: [u8; 16],
    skin: *mut *const Skin,
}

impl WindowOpen {
    /// A window named `name` on `layout` (for testing resolvers).
    pub const fn new(name: [u8; 16], layout: Layout) -> WindowOpen {
        WindowOpen {
            size: size_of::<WindowOpen>() as u32,
            layout: layout.slot(),
            name,
            skin: core::ptr::null_mut(),
        }
    }

    /// The window's name: its Name16 up to the first NUL (at most 16 bytes).
    pub fn name(&self) -> &[u8] {
        name_bytes(&self.name)
    }

    /// Whether the window is `key` (compared on its first 16 bytes, as the
    /// game stores it).
    pub fn is(&self, key: &[u8]) -> bool {
        self.name() == &key[..key.len().min(16)]
    }

    /// Whether the name starts with `prefix`.
    pub fn starts_with(&self, prefix: &[u8]) -> bool {
        self.name().starts_with(prefix)
    }

    /// Whether the name is a ZTR key (`$…`); item-get and other windows are
    /// named by their text.
    pub fn is_key(&self) -> bool {
        self.name.first() == Some(&b'$')
    }

    /// The layout the game gives the window.
    pub fn layout(&self) -> Option<Layout> {
        Layout::from_slot(self.layout)
    }
}

/// A window resolver: the skin of a window, or `None` (not this unit's).
pub type WindowResolver = fn(&WindowOpen) -> Option<&'static Skin>;

/// Which banner.
#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BannerKind {
    /// The mission title (gr_mission3).
    Mission = 1,
    /// The sub-location title card (gr_sublocation).
    SubLocation = 2,
}

impl BannerKind {
    /// Its layout.
    pub const fn layout(self) -> Layout {
        match self {
            BannerKind::Mission => Layout::GrMission3,
            BannerKind::SubLocation => Layout::GrSublocation,
        }
    }

    /// Its point.
    pub const fn point(self) -> u32 {
        match self {
            BannerKind::Mission => points::UI_MISSION_TITLE,
            BannerKind::SubLocation => points::UI_SUBLOCATION_TITLE,
        }
    }
}

/// Longest key the layer reads (keys and banner texts past it are retail).
pub const MAX_KEY: usize = 256;

/// The bytes of the C string at `text` up to [`MAX_KEY`] (empty for null).
///
/// # Safety
/// `text` is null or a NUL-terminated string.
unsafe fn c_bytes<'a>(text: *const u8) -> &'a [u8] {
    if text.is_null() {
        return &[];
    }
    let mut n = 0;
    // SAFETY: caller contract: readable up to its NUL.
    while n < MAX_KEY && unsafe { *text.add(n) } != 0 {
        n += 1;
    }
    // SAFETY: the `n` bytes just read.
    unsafe { core::slice::from_raw_parts(text, n) }
}

/// A banner about to show, as every banner resolver receives it (C ABI).
#[repr(C)]
#[derive(Debug)]
pub struct BannerOpen {
    size: u32,
    kind: u32,
    title: *const u8,
    subtitle: *const u8,
    skin: *mut *const Skin,
}

impl BannerOpen {
    /// A banner of `kind` (for testing resolvers).
    pub const fn new(
        kind: BannerKind,
        title: &'static CStr,
        subtitle: Option<&'static CStr>,
    ) -> BannerOpen {
        BannerOpen {
            size: size_of::<BannerOpen>() as u32,
            kind: kind as u32,
            title: title.as_ptr().cast(),
            subtitle: match subtitle {
                Some(s) => s.as_ptr().cast(),
                None => core::ptr::null(),
            },
            skin: core::ptr::null_mut(),
        }
    }

    /// Which banner (`None`: a kind this SDK does not know).
    pub fn kind(&self) -> Option<BannerKind> {
        [BannerKind::Mission, BannerKind::SubLocation]
            .into_iter()
            .find(|k| *k as u32 == self.kind)
    }

    /// The title key (or text), at most [`MAX_KEY`] bytes.
    pub fn title(&self) -> &[u8] {
        // SAFETY: the game's (or `new`'s) NUL-terminated string, or null.
        unsafe { c_bytes(self.title) }
    }

    /// The subtitle key; empty for a mission title.
    pub fn subtitle(&self) -> &[u8] {
        // SAFETY: as in `title`.
        unsafe { c_bytes(self.subtitle) }
    }
}

/// A banner resolver: the skin of a banner, or `None` (not this unit's).
pub type BannerResolver = fn(&BannerOpen) -> Option<&'static Skin>;

/// Bytes one served text holds (its NUL included).
pub const TEXT_CAP: usize = 1024;
/// Served-text buffers: a buffer is reused only after this many more hits.
pub const RING: usize = 8;
/// Shortest prefix [`serve_texts`] accepts (`$` included).
pub const MIN_PREFIX: usize = 6;

/// Where a text provider writes (C ABI; a buffer of the owner's ring).
#[repr(C)]
#[derive(Debug)]
pub struct TextOut {
    buf: *mut u8,
    cap: usize,
    len: usize,
    font: u32,
}

impl TextOut {
    /// Append `bytes` up to the first NUL; `false` when the text was cut
    /// (at the buffer's end or at a NUL).
    pub fn push(&mut self, bytes: &[u8]) -> bool {
        let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
        let room = self.cap - self.len;
        let n = end.min(room);
        if n > 0 {
            // SAFETY: `buf` holds `cap` bytes; `len + n <= cap`.
            unsafe { core::ptr::copy_nonoverlapping(bytes.as_ptr(), self.buf.add(self.len), n) };
            self.len += n;
        }
        n == bytes.len()
    }

    /// Append UTF-8 `text`, cut at a character boundary when it does not
    /// fit; `false` when it was cut.
    pub fn push_str(&mut self, text: &str) -> bool {
        let room = self.cap - self.len;
        let mut n = text.len().min(room);
        while !text.is_char_boundary(n) {
            n -= 1;
        }
        self.push(&text.as_bytes()[..n]) && n == text.len()
    }

    /// The text so far.
    pub fn as_bytes(&self) -> &[u8] {
        // SAFETY: the `len` bytes written.
        unsafe { core::slice::from_raw_parts(self.buf, self.len) }
    }

    /// The text is already in the game's font bytes: the game copies it
    /// as it is (Assign `formatted = 0`). By default it is UTF-8 and the
    /// game converts it (`formatted = 1`).
    pub fn font_bytes(&mut self) {
        self.font = 1;
    }
}

/// A text provider: write the text of `key` (the whole key, the prefix
/// included) and return `true`, or `false` to leave the key to the game.
pub type TextProvider = fn(key: &[u8], out: &mut TextOut) -> bool;

/// One unit's served prefix (C ABI; read by every unit that serves).
#[repr(C)]
struct Served {
    size: u32,
    len: u32,
    prefix: *const u8,
    provider: usize,
}

/// One served-text request (C ABI).
#[repr(C)]
struct TextRequest {
    size: u32,
    key_len: u32,
    key: *const u8,
    out: *mut TextOut,
}

/// Why [`serve_texts`] refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServeError {
    /// The prefix must start with `$`, hold at least [`MIN_PREFIX`] bytes,
    /// fewer than [`MAX_KEY`], and no NUL.
    Prefix,
    /// The prefix overlaps one another unit (or this one) serves.
    Overlaps,
    /// The hub refused.
    Hub(HubError),
}

impl From<HubError> for ServeError {
    fn from(e: HubError) -> Self {
        ServeError::Hub(e)
    }
}

impl fmt::Display for ServeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ServeError::Prefix => {
                f.write_str("a served prefix starts with $, holds at least 6 bytes and no NUL")
            }
            ServeError::Overlaps => f.write_str("the prefix overlaps one that is already served"),
            ServeError::Hub(e) => write!(f, "{e}"),
        }
    }
}

/// The owner's served-text buffers.
pub struct Ring(Mutex<RingSlots>);

struct RingSlots {
    next: usize,
    slots: [[u8; TEXT_CAP]; RING],
}

impl Ring {
    /// Empty buffers.
    pub const fn new() -> Ring {
        Ring(Mutex::new(RingSlots {
            next: 0,
            slots: [[0; TEXT_CAP]; RING],
        }))
    }
}

impl Default for Ring {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Debug for Ring {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Ring")
    }
}

// ---- dispatch (in the registering unit's SDK copy) ------------------------

/// A window or banner resolver's answer: the skin pointer into `out`.
///
/// # Safety
/// `out` is null or the owner's writable slot; `answer` likewise.
unsafe fn answer_skin(skin: Option<&'static Skin>, out: *mut *const Skin, answer: *mut i32) -> i32 {
    match skin {
        Some(skin) if !out.is_null() && !answer.is_null() => {
            // SAFETY: caller contract.
            unsafe {
                *out = skin;
                *answer = 1;
            }
            1
        }
        _ => 0,
    }
}

unsafe extern "C" fn window_dispatch(args: *const c_void, user: usize, answer: *mut i32) -> i32 {
    // SAFETY: the owner passes its record, valid for the call.
    let Some(open) = (unsafe { args.cast::<WindowOpen>().as_ref() }) else {
        return 0;
    };
    if (open.size as usize) < size_of::<WindowOpen>() || user == 0 {
        return 0;
    }
    // SAFETY: `user` was stored from a `WindowResolver` by `on_window`.
    let resolve = unsafe { core::mem::transmute::<usize, WindowResolver>(user) };
    let skin = catch_unwind(AssertUnwindSafe(|| resolve(open)))
        .ok()
        .flatten();
    // SAFETY: the owner's slots.
    unsafe { answer_skin(skin, open.skin, answer) }
}

unsafe extern "C" fn banner_dispatch(args: *const c_void, user: usize, answer: *mut i32) -> i32 {
    // SAFETY: the owner passes its record, valid for the call.
    let Some(open) = (unsafe { args.cast::<BannerOpen>().as_ref() }) else {
        return 0;
    };
    if (open.size as usize) < size_of::<BannerOpen>() || user == 0 {
        return 0;
    }
    // SAFETY: `user` was stored from a `BannerResolver` by `on_banner`.
    let resolve = unsafe { core::mem::transmute::<usize, BannerResolver>(user) };
    let skin = catch_unwind(AssertUnwindSafe(|| resolve(open)))
        .ok()
        .flatten();
    // SAFETY: the owner's slots.
    unsafe { answer_skin(skin, open.skin, answer) }
}

/// The prefix of a served record at `user` (`None`: not one).
///
/// # Safety
/// `user` is 0 or a `Served` leaked by `serve_texts` (of any SDK copy).
unsafe fn served<'a>(user: usize) -> Option<(&'a [u8], usize)> {
    // SAFETY: caller contract.
    let s = unsafe { (user as *const Served).as_ref() }?;
    if (s.size as usize) < size_of::<Served>() || s.prefix.is_null() || s.provider == 0 {
        return None;
    }
    // SAFETY: a `'static` prefix of `len` bytes.
    Some((
        unsafe { core::slice::from_raw_parts(s.prefix, s.len as usize) },
        s.provider,
    ))
}

unsafe extern "C" fn text_dispatch(args: *const c_void, user: usize, answer: *mut i32) -> i32 {
    // SAFETY: the owner passes its record, valid for the call.
    let Some(request) = (unsafe { args.cast::<TextRequest>().as_ref() }) else {
        return 0;
    };
    // SAFETY: `user` is this unit's `Served`.
    let Some((prefix, provider)) = (unsafe { served(user) }) else {
        return 0;
    };
    if (request.size as usize) < size_of::<TextRequest>()
        || request.key.is_null()
        || request.out.is_null()
        || answer.is_null()
    {
        return 0;
    }
    // SAFETY: the owner's key of `key_len` bytes and its buffer, for the call.
    let (key, out) = unsafe {
        (
            core::slice::from_raw_parts(request.key, request.key_len as usize),
            &mut *request.out,
        )
    };
    if !key.starts_with(prefix) {
        return 0;
    }
    // SAFETY: stored from a `TextProvider` by `serve_texts`.
    let provide = unsafe { core::mem::transmute::<usize, TextProvider>(provider) };
    if catch_unwind(AssertUnwindSafe(|| provide(key, out))).unwrap_or(false) {
        // SAFETY: checked non-null.
        unsafe { *answer = 1 };
        1
    } else {
        out.len = 0;
        out.font = 0;
        0
    }
}

// ---- registration ---------------------------------------------------------

/// Register a window resolver (`ui.window_open` must be open: see [`open`]).
pub fn on_window(unit: &Unit, resolver: WindowResolver) -> Result<(), HubError> {
    unit.subscribe(
        points::UI_WINDOW_OPEN,
        0,
        false,
        window_dispatch,
        resolver as usize,
    )
}

/// Register a banner resolver for both banners (both points must be open).
pub fn on_banner(unit: &Unit, resolver: BannerResolver) -> Result<(), HubError> {
    let user = resolver as usize;
    unit.subscribe(points::UI_MISSION_TITLE, 0, false, banner_dispatch, user)?;
    if let Err(e) = unit.subscribe(
        points::UI_SUBLOCATION_TITLE,
        0,
        false,
        banner_dispatch,
        user,
    ) {
        unit.unsubscribe(points::UI_MISSION_TITLE, 0);
        return Err(e);
    }
    Ok(())
}

/// Serve every key that starts with `prefix` from `provider` (`ui.text_assign`
/// must be open). A prefix that overlaps a served one (one starts with the
/// other) is refused.
pub fn serve_texts(
    unit: &Unit,
    prefix: &'static [u8],
    provider: TextProvider,
) -> Result<(), ServeError> {
    if prefix.len() < MIN_PREFIX
        || prefix.len() >= MAX_KEY
        || prefix[0] != b'$'
        || prefix.contains(&0)
    {
        return Err(ServeError::Prefix);
    }
    for s in unit.subscribers(points::UI_TEXT_ASSIGN)? {
        // SAFETY: every `ui.text_assign` subscriber's value is a `Served`.
        if let Some((other, _)) = unsafe { served(s.user) }
            && (other.starts_with(prefix) || prefix.starts_with(other))
        {
            return Err(ServeError::Overlaps);
        }
    }
    let record = Box::into_raw(Box::new(Served {
        size: size_of::<Served>() as u32,
        len: prefix.len() as u32,
        prefix: prefix.as_ptr(),
        provider: provider as usize,
    }));
    if let Err(e) = unit.subscribe(
        points::UI_TEXT_ASSIGN,
        0,
        false,
        text_dispatch,
        record as usize,
    ) {
        // SAFETY: never published.
        drop(unsafe { Box::from_raw(record) });
        return Err(e.into());
    }
    Ok(())
}

// ---- the owner's detour bodies --------------------------------------------

/// `ui.window_open`: a window named `name` opens. Asks the resolvers and
/// paints the first skin into the window layouts (retail when none).
pub fn window_open(unit: &Unit, gui: &dyn Gui, painter: &Painter, name: [u8; 16]) -> Outcome {
    let layout = if gui.syswin2() {
        Layout::GrSyswin2
    } else {
        Layout::Gr103
    };
    let mut skin: *const Skin = core::ptr::null();
    let mut open = WindowOpen::new(name, layout);
    open.skin = &mut skin;
    // SAFETY: a `WindowOpen`, what `ui.window_open` subscribers read.
    let _ = unsafe {
        unit.offer(
            points::UI_WINDOW_OPEN,
            0,
            (&open as *const WindowOpen).cast(),
        )
    };
    // SAFETY: null or a `'static` skin of a pinned unit.
    paint(gui, painter, &WINDOW_LAYOUTS, unsafe { skin.as_ref() })
}

/// `ui.mission_title` / `ui.sublocation_title`: a banner shows. Asks the
/// resolvers and paints the first skin into the banner's layout.
///
/// # Safety
/// `title` and `subtitle` are null or NUL-terminated strings.
pub unsafe fn banner_open(
    unit: &Unit,
    gui: &dyn Gui,
    painter: &Painter,
    kind: BannerKind,
    title: *const u8,
    subtitle: *const u8,
) -> Outcome {
    let mut skin: *const Skin = core::ptr::null();
    let open = BannerOpen {
        size: size_of::<BannerOpen>() as u32,
        kind: kind as u32,
        title,
        subtitle,
        skin: &mut skin,
    };
    // SAFETY: a `BannerOpen`, what banner subscribers read.
    let _ = unsafe { unit.offer(kind.point(), 0, (&open as *const BannerOpen).cast()) };
    // SAFETY: null or a `'static` skin of a pinned unit.
    paint(gui, painter, &[kind.layout()], unsafe { skin.as_ref() })
}

/// `ui.text_assign`: the source and `formatted` flag Assign gets. A served
/// key becomes the provider's text in a ring buffer (`formatted` 1, or 0
/// for font bytes); anything else is returned unchanged.
///
/// # Safety
/// `source` is null or a NUL-terminated string.
pub unsafe fn text_assign(
    unit: &Unit,
    ring: &Ring,
    source: *const u8,
    formatted: i32,
) -> (*const u8, i32) {
    let retail = (source, formatted);
    // SAFETY: caller contract.
    if source.is_null() || unsafe { *source } != b'$' {
        return retail;
    }
    // SAFETY: caller contract.
    let key = unsafe { c_bytes(source) };
    if key.len() >= MAX_KEY {
        return retail;
    }
    // A provider that assigns a text itself (or another thread) gets retail.
    let Ok(mut ring) = ring.0.try_lock() else {
        return retail;
    };
    let index = ring.next % RING;
    let buf = ring.slots[index].as_mut_ptr();
    let mut out = TextOut {
        buf,
        cap: TEXT_CAP - 1,
        len: 0,
        font: 0,
    };
    let request = TextRequest {
        size: size_of::<TextRequest>() as u32,
        key_len: key.len() as u32,
        key: source,
        out: &mut out,
    };
    // SAFETY: a `TextRequest`, what `ui.text_assign` subscribers read.
    if unsafe {
        unit.offer(
            points::UI_TEXT_ASSIGN,
            0,
            (&request as *const TextRequest).cast(),
        )
    }
    .is_none()
    {
        return retail;
    }
    ring.slots[index][out.len] = 0;
    ring.next = ring.next.wrapping_add(1);
    (buf.cast_const(), if out.font != 0 { 0 } else { 1 })
}

// ---- banners from native code ---------------------------------------------

/// The game's banner functions (the live game, or a fake:
/// [`crate::testing::FakeBanners`]).
pub trait BannerCalls {
    /// `Gui_ShowMissionTitle(key, ms)`; `false` when it cannot be called.
    fn mission_title(&self, key: *const u8, ms: i32) -> bool;
    /// `Gui_ShowSubLocationTitle(title, subtitle, one, time)`: its result.
    fn sublocation_title(
        &self,
        title: *const u8,
        subtitle: *const u8,
        one: i32,
        time: f32,
    ) -> Option<i32>;
}

/// Show the mission title `key` (a ZTR key or text) for `ms` through
/// `calls`. The key must outlive the banner (the game keeps its pointer).
pub fn show_mission_title_with(calls: &dyn BannerCalls, key: &'static CStr, ms: i32) -> bool {
    !key.is_empty() && calls.mission_title(key.as_ptr().cast(), ms)
}

/// Show the sub-location title card `title` / `subtitle` through `calls`;
/// `time > 0` closes it by itself. The game's result (the widget id, or
/// -2 for a timed card).
pub fn show_sublocation_title_with(
    calls: &dyn BannerCalls,
    title: &'static CStr,
    subtitle: &'static CStr,
    time: f32,
) -> Option<i32> {
    if title.is_empty() {
        return None;
    }
    calls.sublocation_title(title.as_ptr().cast(), subtitle.as_ptr().cast(), 1, time)
}

/// [`show_mission_title_with`] the live game: on the game thread (a hook
/// or a gateway handler), after [`open`]. `false` off the game.
pub fn show_mission_title(key: &'static CStr, ms: i32) -> bool {
    #[cfg(all(windows, target_arch = "x86"))]
    {
        show_mission_title_with(&native::LiveBanners, key, ms)
    }
    #[cfg(not(all(windows, target_arch = "x86")))]
    {
        let _ = (key, ms);
        false
    }
}

/// [`show_sublocation_title_with`] the live game (as [`show_mission_title`]).
pub fn show_sublocation_title(
    title: &'static CStr,
    subtitle: &'static CStr,
    time: f32,
) -> Option<i32> {
    #[cfg(all(windows, target_arch = "x86"))]
    {
        show_sublocation_title_with(&native::LiveBanners, title, subtitle, time)
    }
    #[cfg(not(all(windows, target_arch = "x86")))]
    {
        let _ = (title, subtitle, time);
        None
    }
}

// ---- open / close ---------------------------------------------------------

/// The owner detours, in [`profiles::POINTS`] order (0: none).
pub type Detours = [usize; 4];

/// The SDK's owner detours (32-bit Windows; zeros elsewhere).
pub fn detours() -> Detours {
    #[cfg(all(windows, target_arch = "x86"))]
    {
        native::detours()
    }
    #[cfg(not(all(windows, target_arch = "x86")))]
    {
        [0; 4]
    }
}

/// The trampolines [`open`] installs into, in [`profiles::POINTS`] order.
pub static TRAMPOLINES: [AtomicUsize; 4] = [const { AtomicUsize::new(0) }; 4];

type Opened = Vec<(usize, &'static AtomicUsize)>;

#[cfg(all(windows, target_arch = "x86"))]
fn opened<R>(f: impl FnOnce(&mut Opened) -> R) -> R {
    static OPENED: Mutex<Opened> = Mutex::new(Vec::new());
    f(&mut OPENED.lock().unwrap_or_else(|e| e.into_inner()))
}

#[cfg(not(all(windows, target_arch = "x86")))]
fn opened<R>(f: impl FnOnce(&mut Opened) -> R) -> R {
    thread_local! {
        static OPENED: core::cell::RefCell<Opened> = const { core::cell::RefCell::new(Vec::new()) };
    }
    OPENED.with(|o| f(&mut o.borrow_mut()))
}

/// Disable and remove every hook this DLL's [`open_with`] installed.
fn remove_opened(host: &Host) {
    let hooks = opened(core::mem::take);
    if let Some(control) = host.hooks() {
        for (target, slot) in hooks {
            let _ = control.disable(target);
            let _ = control.remove(target);
            slot.store(0, Ordering::Release);
        }
    }
}

/// Open the layer's points `wanted` ([`points::UI_WINDOW_OPEN`], …) in
/// `init`: verify the game's UI sites, then hook each point or chain to its
/// owner. `&[]` only verifies (for [`show_mission_title`] alone). Logs the
/// outcome; on failure nothing stays hooked.
pub fn open(
    init: &Init,
    code: &dyn Code,
    memory: &dyn Memory,
    wanted: &[u32],
) -> Result<Vec<(u32, Role)>, HubError> {
    let unit = Unit::live(init.host().game())?;
    #[cfg(all(windows, target_arch = "x86"))]
    if let Some(profile) = profile(init.host().game()) {
        native::prepare(init.host(), profile);
    }
    let result = open_with(init, &unit, code, memory, &detours(), &TRAMPOLINES, wanted);
    #[cfg(all(windows, target_arch = "x86"))]
    if result.is_err() {
        native::clear();
    }
    result
}

/// [`open`] with an explicit hub view, owner detours and trampoline slots.
pub fn open_with(
    init: &Init,
    unit: &Unit,
    code: &dyn Code,
    memory: &dyn Memory,
    detours: &Detours,
    trampolines: &'static [AtomicUsize; 4],
    wanted: &[u32],
) -> Result<Vec<(u32, Role)>, HubError> {
    let host = init.host();
    let result = open_steps(init, unit, code, memory, detours, trampolines, wanted);
    match &result {
        Ok(roles) => {
            for &(point, role) in roles {
                let name = points::name(point).unwrap_or("?");
                match role {
                    Role::Install => host.info(format_args!(
                        "{TAG}: {name} @ {:#010x} hooked",
                        unit.record(point).ok().flatten().map_or(0, |r| r.target)
                    )),
                    _ => host.info(format_args!(
                        "{TAG}: {name} chained to the unit at {:#010x}",
                        unit.record(point).ok().flatten().map_or(0, |r| r.owner)
                    )),
                }
            }
        }
        Err(why) => host.warn(format_args!(
            "{TAG}: not installed ({why}); the game keeps its own windows, banners and texts"
        )),
    }
    result
}

fn open_steps(
    init: &Init,
    unit: &Unit,
    code: &dyn Code,
    memory: &dyn Memory,
    detours: &Detours,
    trampolines: &'static [AtomicUsize; 4],
    wanted: &[u32],
) -> Result<Vec<(u32, Role)>, HubError> {
    let host = init.host();
    let (game, image) = (host.game(), host.image());
    let unsupported = |point| HubError::Unsupported { point, game };
    let profile = profile(game).ok_or(unsupported(
        wanted.first().copied().unwrap_or(points::UI_WINDOW_OPEN),
    ))?;
    let read = |rva: u32, out: &mut [u8]| code.read(rva, out);
    for site in profile.sites {
        sites::check(site, image, &read, memory).map_err(|problem| HubError::Site {
            name: site.name,
            rva: site.rva,
            problem,
        })?;
    }
    let mut claims = Vec::new();
    for &point in wanted {
        let i = profiles::index(point).ok_or(unsupported(point))?;
        if detours[i] == 0 {
            return Err(unsupported(point));
        }
        if claims.iter().any(|&(j, _)| j == i) {
            continue;
        }
        claims.push((i, unit.claim(&profile.points[i], image, code, memory)?));
    }
    let installs: Vec<_> = claims
        .iter()
        .filter(|(_, c)| c.role() == Role::Install)
        .copied()
        .collect();
    let specs: Vec<HookSpec<'_>> = installs
        .iter()
        .map(|&(i, c)| HookSpec {
            target: c.target(),
            detour: detours[i],
            original: &trampolines[i],
        })
        .collect();
    if !specs.is_empty() {
        init.install_hooks(&specs).map_err(HubError::Hook)?;
        opened(|o| o.extend(installs.iter().map(|&(i, c)| (c.target(), &trampolines[i]))));
    }
    for &(i, claim) in &claims {
        if claim.role() == Role::Install
            && let Err(e) = claim.commit(detours[i], trampolines[i].load(Ordering::Acquire))
        {
            remove_opened(host);
            return Err(e);
        }
    }
    Ok(claims
        .iter()
        .map(|&(i, c)| (profiles::POINTS[i], c.role()))
        .collect())
}

/// Shutdown: give the painted parts their retail colours back (when this
/// unit owned a point), remove this unit's resolvers and providers, give
/// up its points and remove the hooks [`open`] installed.
pub fn close(host: &Host, unit: &Unit) {
    #[cfg(all(windows, target_arch = "x86"))]
    {
        match native::live_gui() {
            Some(gui) => close_with(host, unit, &gui, &native::PAINTER),
            None => release(host, unit),
        }
        native::clear();
    }
    #[cfg(not(all(windows, target_arch = "x86")))]
    release(host, unit);
}

/// Give up the unit's subscribers and points (nothing was painted live).
fn release(host: &Host, unit: &Unit) {
    if unit.release().points > 0 {
        remove_opened(host);
    }
}

/// [`close`] over an explicit GUI and painter.
pub fn close_with(host: &Host, unit: &Unit, gui: &dyn Gui, painter: &Painter) {
    let owned = unit.release().points;
    if owned > 0 {
        restore(gui, painter);
        remove_opened(host);
    }
}

#[cfg(all(windows, target_arch = "x86"))]
#[path = "ui_native.rs"]
mod native;

#[cfg(test)]
#[path = "ui_tests.rs"]
mod tests;
