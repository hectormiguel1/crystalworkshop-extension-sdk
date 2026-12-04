//! The live game (i686 Windows): the owner's four detours, the resident
//! GUI resources and the banner functions.
use super::profiles::{
    MISSION_TITLE, PART_CORNERS, PART_HEADER, PART_SRC, SUBLOCATION_TITLE, SYSWIN2_SELECT,
    TEXT_ASSIGN, WINDOW_OPEN, YKD_FILE, YKD_MAGIC,
};
use super::{
    BannerCalls, BannerKind, Detours, Gui, Layout, Painter, Part, Profile, Ring, TRAMPOLINES,
    banner_open, text_assign, window_open,
};
use crate::abi::GAME_XIII;
use crate::host::{Host, HostSlot};
use crate::hub::{Unit, native::mapped};
use core::sync::atomic::{AtomicUsize, Ordering};
use std::panic::{AssertUnwindSafe, catch_unwind};

/// What the owner paints (one per DLL).
pub(super) static PAINTER: Painter = Painter::new();
/// The owner's served-text buffers.
pub(super) static RING: Ring = Ring::new();
/// The host, for the painter's log lines.
static HOST: HostSlot = HostSlot::new();

/// Absolute addresses of the opened profile (0: not opened).
pub(super) static GUI_MANAGER: AtomicUsize = AtomicUsize::new(0);
pub(super) static FIND_PART: AtomicUsize = AtomicUsize::new(0);
pub(super) static SHOW_MISSION: AtomicUsize = AtomicUsize::new(0);
pub(super) static SHOW_SUBLOCATION: AtomicUsize = AtomicUsize::new(0);

/// Before the hooks go in: remember the host and the profile's addresses.
pub(super) fn prepare(host: &Host, profile: &Profile) {
    let image = host.image();
    HOST.set(host);
    GUI_MANAGER.store(image.address(profile.gui_manager), Ordering::Release);
    FIND_PART.store(image.address(profile.find_part), Ordering::Release);
    SHOW_MISSION.store(image.address(profile.show_mission_title), Ordering::Release);
    SHOW_SUBLOCATION.store(
        image.address(profile.show_sublocation_title),
        Ordering::Release,
    );
}

/// After a failed open or on shutdown.
pub(super) fn clear() {
    for a in [&GUI_MANAGER, &FIND_PART, &SHOW_MISSION, &SHOW_SUBLOCATION] {
        a.store(0, Ordering::Release);
    }
    HOST.clear();
}

/// # Safety
/// `at` is readable for a `T`.
unsafe fn read<T: Copy>(at: usize) -> T {
    // SAFETY: caller contract.
    unsafe { (at as *const T).read_unaligned() }
}

type FindPartFn = unsafe extern "C" fn(usize, u32) -> usize;

/// The resident resources of one GuiManager.
pub(super) struct LiveGui {
    pub(super) manager: usize,
}

/// The GuiManager of the opened game (`None` before it exists).
pub(super) fn live_gui() -> Option<LiveGui> {
    let global = GUI_MANAGER.load(Ordering::Acquire);
    if global == 0 {
        return None;
    }
    // SAFETY: the verified `g_pGuiManager` global.
    let manager: usize = unsafe { read(global) };
    (manager != 0).then_some(LiveGui { manager })
}

impl Gui for LiveGui {
    fn file(&self, layout: Layout) -> Option<usize> {
        // SAFETY: a live GuiManager's resident table (`+0x864`, slots
        // verified by anchors) and its YkdResource `+0x4`; each pointer is
        // checked before use.
        unsafe {
            let ykd: usize = read(self.manager + layout.offset());
            if ykd == 0 {
                return None;
            }
            let file: usize = read(ykd + YKD_FILE);
            (file != 0 && read::<[u8; 4]>(file) == YKD_MAGIC).then_some(file)
        }
    }
    fn find(&self, file: usize, id: u32) -> Option<usize> {
        let find = FIND_PART.load(Ordering::Acquire);
        if find == 0 {
            return None;
        }
        // SAFETY: the verified cdecl lookup on a loaded YKD file.
        let payload = unsafe { core::mem::transmute::<usize, FindPartFn>(find)(file, id) };
        (payload != 0).then_some(payload)
    }
    fn part(&self, payload: usize) -> Part {
        // SAFETY: a payload from the game's lookup: its record header sits
        // 0x10 bytes before it, and it holds at least 0x40 bytes.
        unsafe {
            Part {
                kind: read(payload - PART_HEADER),
                id: read(payload - PART_HEADER + 4),
                texture: read(payload),
                src: read(payload + PART_SRC),
                corners: read(payload + PART_CORNERS),
            }
        }
    }
    fn set_corners(&self, payload: usize, corners: [u32; 4]) {
        // SAFETY: the corners of a part `paint` matched to its retail
        // fingerprint, in the writable resident resource.
        unsafe { ((payload + PART_CORNERS) as *mut [u32; 4]).write_unaligned(corners) };
    }
    fn syswin2(&self) -> bool {
        // SAFETY: the two GuiManager fields the game's own predicate reads.
        unsafe {
            read::<usize>(self.manager + Layout::GrSyswin2.offset()) != 0
                && read::<u32>(self.manager + SYSWIN2_SELECT) == 1
        }
    }
    fn log(&self, level: u32, line: &str) {
        if let Some(host) = HOST.get() {
            host.log(level, line);
        }
    }
}

fn unpinned() -> bool {
    false
}

/// The owner's view of the hub (mapped before it hooked).
fn owner() -> Option<Unit> {
    mapped(GAME_XIII).map(|t| Unit::new(t, 0, GAME_XIII, unpinned))
}

type WindowFn = unsafe extern "thiscall" fn(
    usize,
    *const [u8; 16],
    u32,
    u32,
    u32,
    u32,
    u32,
    u32,
    u32,
    u32,
    u32,
    u32,
    u32,
) -> i32;
type MissionFn = unsafe extern "thiscall" fn(usize, *const u8, i32, i32, i32);
type SubLocationFn = unsafe extern "thiscall" fn(usize, *const u8, *const u8, f32, i32) -> i32;
type AssignFn = unsafe extern "thiscall" fn(usize, *const u8, i32);

/// `GuiManager_CreateNamedMessageWindow(this, name, …11)`, `RET 0x30`.
#[allow(clippy::too_many_arguments)]
unsafe extern "thiscall" fn window_open_xiii(
    this: usize,
    name: *const [u8; 16],
    a2: u32,
    a3: u32,
    a4: u32,
    a5: u32,
    a6: u32,
    a7: u32,
    a8: u32,
    a9: u32,
    a10: u32,
    a11: u32,
    a12: u32,
) -> i32 {
    if let Some(unit) = owner()
        && this != 0
        && !name.is_null()
    {
        // SAFETY: the game's 16-byte Name16 (not NUL-terminated at 16).
        let name = unsafe { name.read_unaligned() };
        let gui = LiveGui { manager: this };
        let _ = catch_unwind(AssertUnwindSafe(|| {
            window_open(&unit, &gui, &PAINTER, name)
        }));
    }
    match TRAMPOLINES[WINDOW_OPEN].load(Ordering::Acquire) {
        0 => 0,
        // SAFETY: the MinHook trampoline of the verified entry.
        original => unsafe {
            core::mem::transmute::<usize, WindowFn>(original)(
                this, name, a2, a3, a4, a5, a6, a7, a8, a9, a10, a11, a12,
            )
        },
    }
}

fn banner(this: usize, kind: BannerKind, title: *const u8, subtitle: *const u8) {
    if let Some(unit) = owner()
        && this != 0
    {
        let gui = LiveGui { manager: this };
        // SAFETY: the game's NUL-terminated keys (or null).
        let _ = catch_unwind(AssertUnwindSafe(|| unsafe {
            banner_open(&unit, &gui, &PAINTER, kind, title, subtitle)
        }));
    }
}

/// `GuiManager_CreateMissionTitle(this, key, ms, keepId, p4)`, `RET 0x10`.
unsafe extern "thiscall" fn mission_title_xiii(
    this: usize,
    key: *const u8,
    ms: i32,
    keep: i32,
    p4: i32,
) {
    banner(this, BannerKind::Mission, key, core::ptr::null());
    let original = TRAMPOLINES[MISSION_TITLE].load(Ordering::Acquire);
    if original != 0 {
        // SAFETY: the MinHook trampoline of the verified entry.
        unsafe { core::mem::transmute::<usize, MissionFn>(original)(this, key, ms, keep, p4) }
    }
}

/// `GuiManager_CreateSubLocationTitle(this, title, subtitle, time, one)`,
/// `RET 0x10`.
unsafe extern "thiscall" fn sublocation_title_xiii(
    this: usize,
    title: *const u8,
    subtitle: *const u8,
    time: f32,
    one: i32,
) -> i32 {
    banner(this, BannerKind::SubLocation, title, subtitle);
    match TRAMPOLINES[SUBLOCATION_TITLE].load(Ordering::Acquire) {
        0 => 0,
        // SAFETY: the MinHook trampoline of the verified entry.
        original => unsafe {
            core::mem::transmute::<usize, SubLocationFn>(original)(this, title, subtitle, time, one)
        },
    }
}

/// `GuiResourceString::Assign(this, source, formatted)`, `RET 8`.
unsafe extern "thiscall" fn text_assign_xiii(this: usize, source: *const u8, formatted: i32) {
    let (source, formatted) = match owner() {
        // SAFETY: the game's source string (or null).
        Some(unit) => catch_unwind(AssertUnwindSafe(|| unsafe {
            text_assign(&unit, &RING, source, formatted)
        }))
        .unwrap_or((source, formatted)),
        None => (source, formatted),
    };
    let original = TRAMPOLINES[TEXT_ASSIGN].load(Ordering::Acquire);
    if original != 0 {
        // SAFETY: the MinHook trampoline of the verified entry.
        unsafe { core::mem::transmute::<usize, AssignFn>(original)(this, source, formatted) }
    }
}

/// The detours' addresses.
pub(super) fn detours() -> Detours {
    [
        window_open_xiii as WindowFn as usize,
        mission_title_xiii as MissionFn as usize,
        sublocation_title_xiii as SubLocationFn as usize,
        text_assign_xiii as AssignFn as usize,
    ]
}

type ShowMissionFn = unsafe extern "C" fn(*const u8, i32);
type ShowSubLocationFn = unsafe extern "C" fn(*const u8, *const u8, i32, f32) -> i32;

/// The verified banner functions of the opened game.
pub(super) struct LiveBanners;

impl BannerCalls for LiveBanners {
    fn mission_title(&self, key: *const u8, ms: i32) -> bool {
        match SHOW_MISSION.load(Ordering::Acquire) {
            0 => false,
            // SAFETY: verified cdecl `Gui_ShowMissionTitle(key, ms)`.
            f => {
                unsafe { core::mem::transmute::<usize, ShowMissionFn>(f)(key, ms) };
                true
            }
        }
    }
    fn sublocation_title(
        &self,
        title: *const u8,
        subtitle: *const u8,
        one: i32,
        time: f32,
    ) -> Option<i32> {
        match SHOW_SUBLOCATION.load(Ordering::Acquire) {
            0 => None,
            // SAFETY: verified cdecl `Gui_ShowSubLocationTitle(title, sub, one, time)`.
            f => Some(unsafe {
                core::mem::transmute::<usize, ShowSubLocationFn>(f)(title, subtitle, one, time)
            }),
        }
    }
}
