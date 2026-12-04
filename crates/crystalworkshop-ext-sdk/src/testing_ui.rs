//! Fakes for the UI layer: resident GUI resources and the banner functions.
use crate::ui::{BannerCalls, Gui, Layout, Part, PartColours, Skin};
use core::cell::{Cell, RefCell};
use std::collections::BTreeMap;

/// Fake resident layouts: parts by layout and id, the window layout
/// predicate and the log.
///
/// ```
/// use crystalworkshop_ext_sdk::testing::FakeGui;
/// use crystalworkshop_ext_sdk::ui::{Layout, Part, Painter, paint};
/// let gui = FakeGui::new();
/// gui.add(Layout::Gr103, Part { id: 44, corners: [1, 2, 3, 4], ..Part::default() });
/// assert_eq!(gui.corners(Layout::Gr103, 44), Some([1, 2, 3, 4]));
/// assert_eq!(paint(&gui, &Painter::new(), &Layout::ALL, None).restored, 0);
/// ```
#[derive(Debug, Default)]
pub struct FakeGui {
    loaded: RefCell<BTreeMap<u32, usize>>,
    parts: RefCell<BTreeMap<usize, Part>>,
    syswin2: Cell<bool>,
    writes: Cell<usize>,
    lines: RefCell<Vec<(u32, String)>>,
}

const FILES: usize = 0x1000_0000;

fn file_of(layout: Layout) -> usize {
    FILES + layout.slot() as usize * 0x10_0000
}

fn payload_of(layout: Layout, id: u32) -> usize {
    file_of(layout) + 0x100 + id as usize * 0x40
}

impl FakeGui {
    /// Nothing loaded.
    pub fn new() -> FakeGui {
        FakeGui::default()
    }

    /// Every part of `skins` loaded at its retail fingerprint.
    pub fn retail(skins: &[&Skin]) -> FakeGui {
        let gui = FakeGui::new();
        for p in skins.iter().flat_map(|s| s.parts()) {
            gui.add(p.layout().expect("a known layout"), retail(p));
        }
        gui
    }

    /// Load `part` into `layout` (loading the layout).
    pub fn add(&self, layout: Layout, part: Part) {
        self.loaded
            .borrow_mut()
            .insert(layout.slot(), file_of(layout));
        self.parts
            .borrow_mut()
            .insert(payload_of(layout, part.id), part);
    }

    /// Unload `layout` (its parts stay where they were).
    pub fn unload(&self, layout: Layout) {
        self.loaded.borrow_mut().remove(&layout.slot());
    }

    /// The part `id` of `layout`.
    pub fn part_of(&self, layout: Layout, id: u32) -> Option<Part> {
        self.parts.borrow().get(&payload_of(layout, id)).copied()
    }

    /// The corners of part `id` of `layout`.
    pub fn corners(&self, layout: Layout, id: u32) -> Option<[u32; 4]> {
        self.part_of(layout, id).map(|p| p.corners)
    }

    /// Another component writes `corners` into part `id` of `layout`.
    pub fn set(&self, layout: Layout, id: u32, corners: [u32; 4]) {
        if let Some(p) = self.parts.borrow_mut().get_mut(&payload_of(layout, id)) {
            p.corners = corners;
        }
    }

    /// Whether message windows take gr_syswin2.
    pub fn set_syswin2(&self, on: bool) {
        self.syswin2.set(on);
    }

    /// Corner writes by the painter so far.
    pub fn writes(&self) -> usize {
        self.writes.get()
    }

    /// The log lines.
    pub fn lines(&self) -> Vec<(u32, String)> {
        self.lines.borrow().clone()
    }

    /// Whether a log line contains `text`.
    pub fn logged(&self, text: &str) -> bool {
        self.lines.borrow().iter().any(|l| l.1.contains(text))
    }
}

/// The retail part a [`PartColours`] fingerprints.
pub fn retail(p: &PartColours) -> Part {
    Part {
        kind: p.kind,
        id: p.part,
        texture: p.texture,
        src: p.src,
        corners: p.retail,
    }
}

impl Gui for FakeGui {
    fn file(&self, layout: Layout) -> Option<usize> {
        self.loaded.borrow().get(&layout.slot()).copied()
    }
    fn find(&self, file: usize, id: u32) -> Option<usize> {
        let at = file + 0x100 + id as usize * 0x40;
        self.parts.borrow().contains_key(&at).then_some(at)
    }
    fn part(&self, payload: usize) -> Part {
        self.parts
            .borrow()
            .get(&payload)
            .copied()
            .unwrap_or_default()
    }
    fn set_corners(&self, payload: usize, corners: [u32; 4]) {
        self.writes.set(self.writes.get() + 1);
        if let Some(p) = self.parts.borrow_mut().get_mut(&payload) {
            p.corners = corners;
        }
    }
    fn syswin2(&self) -> bool {
        self.syswin2.get()
    }
    fn log(&self, level: u32, line: &str) {
        self.lines.borrow_mut().push((level, line.to_owned()));
    }
}

/// One banner call a [`FakeBanners`] received.
#[derive(Clone, Debug, PartialEq)]
pub enum BannerCall {
    /// `Gui_ShowMissionTitle(key, ms)`.
    Mission(String, i32),
    /// `Gui_ShowSubLocationTitle(title, subtitle, one, time)`.
    SubLocation(String, String, i32, f32),
}

/// Fake banner functions: records each call; `available: false` acts as a
/// game where they cannot be called.
#[derive(Debug)]
pub struct FakeBanners {
    /// Whether the functions can be called.
    pub available: bool,
    /// The calls so far.
    pub calls: RefCell<Vec<BannerCall>>,
}

impl Default for FakeBanners {
    fn default() -> Self {
        FakeBanners {
            available: true,
            calls: RefCell::default(),
        }
    }
}

fn text(at: *const u8) -> String {
    if at.is_null() {
        return String::new();
    }
    // SAFETY: the callers pass `CStr` pointers.
    unsafe { core::ffi::CStr::from_ptr(at.cast()) }
        .to_string_lossy()
        .into_owned()
}

impl BannerCalls for FakeBanners {
    fn mission_title(&self, key: *const u8, ms: i32) -> bool {
        if self.available {
            self.calls
                .borrow_mut()
                .push(BannerCall::Mission(text(key), ms));
        }
        self.available
    }
    fn sublocation_title(
        &self,
        title: *const u8,
        subtitle: *const u8,
        one: i32,
        time: f32,
    ) -> Option<i32> {
        if !self.available {
            return None;
        }
        self.calls.borrow_mut().push(BannerCall::SubLocation(
            text(title),
            text(subtitle),
            one,
            time,
        ));
        Some(if time > 0.0 { -2 } else { 7 })
    }
}
