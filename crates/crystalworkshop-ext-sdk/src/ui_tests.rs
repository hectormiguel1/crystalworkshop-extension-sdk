//! Unit tests: every shared case of `tests/support/ui_cases.rs`, plus the
//! detours and live resources of the 32-bit Windows process.
#[allow(dead_code)]
mod cases {
    include!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/support/ui_cases.rs"
    ));
}

/// In the 32-bit Windows process the hooks `open` installs are one list
/// per DLL (not per thread): the cases that open and close run one at a
/// time.
static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

macro_rules! cases {
    ($($(#[$m:meta])* $name:ident),* $(,)?) => {$(
        $(#[$m])*
        #[test]
        fn $name() {
            let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
            cases::$name();
        }
    )*};
}

cases!(
    names_match_on_their_sixteen_bytes,
    recolour_keeps_alpha_and_relative_brightness,
    the_profile_is_verified_for_xiii_only,
    two_units_skin_their_own_windows_and_a_third_stays_retail,
    the_first_registered_skin_wins_for_one_name,
    the_syswin2_predicate_picks_the_layout,
    another_mods_colours_are_never_overwritten,
    the_painter_has_bounded_room,
    banner_skins_follow_the_banner_key,
    banners_can_be_shown_from_native_code,
    served_keys_get_the_units_text,
    served_prefixes_never_overlap,
    open_installs_the_points_once_and_a_second_unit_chains,
    install_fails_closed_on_another_build,
    #[cfg(not(all(windows, target_arch = "x86")))]
    the_live_layer_is_absent_off_the_game,
    records_and_errors_read_well,
);

#[test]
fn every_case_is_listed_once() {
    let mut names: Vec<&str> = cases::CASES.iter().map(|c| c.0).collect();
    let n = names.len();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), n);
}

/// The detours over a fake GuiManager in this process (Wine).
#[cfg(all(windows, target_arch = "x86"))]
mod native {
    use super::super::native::{
        self as live, FIND_PART, GUI_MANAGER, SHOW_MISSION, SHOW_SUBLOCATION,
    };
    use super::super::profiles::{MISSION_TITLE, SUBLOCATION_TITLE, TEXT_ASSIGN, WINDOW_OPEN};
    use super::super::{TRAMPOLINES, *};
    use super::cases::*;
    use crate::abi::GAME_XIII;
    use crate::hub::Unit;
    use crate::testing::FakeMemory;
    use core::sync::atomic::Ordering;
    use std::sync::Mutex;

    /// One fake resident layout: YkdResource, file, and parts (header
    /// 0x10 bytes + 0x40-byte payload each).
    #[repr(C, align(16))]
    struct Ykd {
        resource: [usize; 2],
        file: [u8; 0x10],
        parts: [[u8; 0x50]; 4],
    }

    static LAYOUT: Mutex<usize> = Mutex::new(0);

    fn ykd() -> &'static mut Ykd {
        let at = *LAYOUT.lock().unwrap();
        // SAFETY: leaked once below, used by one test at a time.
        unsafe { &mut *(at as *mut Ykd) }
    }

    /// `FindPartPayloadByResourceId(file, id)` over the fake parts.
    extern "C" fn find(file: usize, id: u32) -> usize {
        let y = ykd();
        if file != y.file.as_ptr() as usize {
            return 0;
        }
        for p in y.parts.iter() {
            if u32::from_le_bytes(p[4..8].try_into().unwrap()) == id {
                return p.as_ptr() as usize + 0x10;
            }
        }
        0
    }

    fn put(part: &mut [u8; 0x50], p: &PartColours) {
        let r = crate::testing::retail(p);
        part[..4].copy_from_slice(&r.kind.to_le_bytes());
        part[4..8].copy_from_slice(&r.id.to_le_bytes());
        part[0x10..0x20].copy_from_slice(&r.texture);
        for (i, v) in r.src.iter().chain(r.corners.iter()).enumerate() {
            let at = if i < 4 {
                0x20 + 4 * i
            } else {
                0x40 + 4 * (i - 4)
            };
            part[at..at + 4].copy_from_slice(&v.to_le_bytes());
        }
    }

    fn corners(i: usize) -> [u32; 4] {
        let p = &ykd().parts[i];
        core::array::from_fn(|k| {
            u32::from_le_bytes(p[0x40 + 4 * k..0x44 + 4 * k].try_into().unwrap())
        })
    }

    /// A GuiManager with `layout` in its resident table, the fake parts of
    /// TEAL (gr103 44, 48) and MISSION/CARD loaded, and the live
    /// addresses pointing at the fakes.
    fn manager(layout: Layout) -> usize {
        let y: &'static mut Ykd = Box::leak(Box::new(Ykd {
            resource: [0; 2],
            file: *b"YKD_\0\0\0\0\0\0\0\0\0\0\0\0",
            parts: [[0; 0x50]; 4],
        }));
        y.resource[1] = y.file.as_ptr() as usize;
        put(&mut y.parts[0], &TEAL_PARTS[0]);
        put(&mut y.parts[1], &TEAL_PARTS[1]);
        put(&mut y.parts[2], &MISSION_PARTS[0]);
        put(&mut y.parts[3], &CARD_PARTS[0]);
        *LAYOUT.lock().unwrap() = y as *mut Ykd as usize;
        let gui: &'static mut [u8; 0xa60] = Box::leak(Box::new([0; 0xa60]));
        let ykd_at = y.resource.as_ptr() as usize;
        for l in [layout, Layout::GrMission3, Layout::GrSublocation] {
            gui[l.offset()..l.offset() + 4].copy_from_slice(&(ykd_at as u32).to_le_bytes());
        }
        let global: &'static mut usize = Box::leak(Box::new(gui.as_ptr() as usize));
        GUI_MANAGER.store(global as *mut usize as usize, Ordering::Release);
        FIND_PART.store(
            find as extern "C" fn(usize, u32) -> usize as usize,
            Ordering::Release,
        );
        gui.as_ptr() as usize
    }

    static CALLS: Mutex<Vec<Vec<u32>>> = Mutex::new(Vec::new());

    fn calls() -> Vec<Vec<u32>> {
        core::mem::take(&mut *CALLS.lock().unwrap())
    }

    #[allow(clippy::too_many_arguments)]
    unsafe extern "thiscall" fn window_original(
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
        CALLS.lock().unwrap().push(vec![
            this as u32,
            name as u32,
            a2,
            a3,
            a4,
            a5,
            a6,
            a7,
            a8,
            a9,
            a10,
            a11,
            a12,
        ]);
        77
    }
    unsafe extern "thiscall" fn mission_original(
        this: usize,
        key: *const u8,
        ms: i32,
        keep: i32,
        p4: i32,
    ) {
        CALLS.lock().unwrap().push(vec![
            this as u32,
            key as u32,
            ms as u32,
            keep as u32,
            p4 as u32,
        ]);
    }
    unsafe extern "thiscall" fn sublocation_original(
        this: usize,
        title: *const u8,
        sub: *const u8,
        time: f32,
        one: i32,
    ) -> i32 {
        CALLS.lock().unwrap().push(vec![
            this as u32,
            title as u32,
            sub as u32,
            time.to_bits(),
            one as u32,
        ]);
        -2
    }
    unsafe extern "thiscall" fn assign_original(this: usize, source: *const u8, formatted: i32) {
        // SAFETY: NUL-terminated (the test's literals or the ring).
        let text = unsafe { core::ffi::CStr::from_ptr(source.cast()) }.to_bytes();
        let mut call = vec![this as u32, formatted as u32];
        call.extend(text.iter().map(|&b| b as u32));
        CALLS.lock().unwrap().push(call);
    }

    /// The live unit owns every point with the SDK detours and the test's
    /// originals as trampolines.
    fn owner() -> Unit {
        let unit = Unit::live(GAME_XIII).unwrap();
        unit.release();
        type MissionFn = unsafe extern "thiscall" fn(usize, *const u8, i32, i32, i32);
        type SubFn = unsafe extern "thiscall" fn(usize, *const u8, *const u8, f32, i32) -> i32;
        type AssignFn = unsafe extern "thiscall" fn(usize, *const u8, i32);
        let originals = [
            window_original as WindowFn as usize,
            mission_original as MissionFn as usize,
            sublocation_original as SubFn as usize,
            assign_original as AssignFn as usize,
        ];
        let d = live::detours();
        for i in [WINDOW_OPEN, MISSION_TITLE, SUBLOCATION_TITLE, TEXT_ASSIGN] {
            unit.claim(
                &profiles::XIII.points[i],
                crate::image::Image {
                    base: BASE,
                    size: 0x100_0000,
                },
                &retail_code(),
                &FakeMemory::default(),
            )
            .unwrap()
            .commit(d[i], originals[i])
            .unwrap();
            TRAMPOLINES[i].store(originals[i], Ordering::Release);
        }
        unit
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

    #[test]
    fn the_window_detour_skins_then_calls_the_original() {
        let _one = super::SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let unit = owner();
        on_window(&unit, crucible).unwrap();
        let gui = manager(Layout::Gr103);
        // SAFETY: the SDK's thiscall detour.
        let entry: WindowFn = unsafe { core::mem::transmute(live::detours()[WINDOW_OPEN]) };
        let name = name16(b"$m_ct_coli_title");
        let id = unsafe { entry(gui, &name, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12) };
        assert_eq!(id, 77, "the original's result");
        assert_eq!(
            calls(),
            [vec![
                gui as u32,
                &name as *const _ as u32,
                2,
                3,
                4,
                5,
                6,
                7,
                8,
                9,
                10,
                11,
                12
            ]]
        );
        assert_eq!(corners(0), TEAL_PARTS[0].colours);
        assert_eq!(corners(1), TEAL_PARTS[1].colours);
        // A retail window: retail colours, the original still runs.
        let retail = name16(b"$m_res_fl_msc02");
        unsafe { entry(gui, &retail, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0) };
        assert_eq!(calls().len(), 1);
        assert_eq!((corners(0), corners(1)), (GLASS, RIM));
        // gr_syswin2 selected (+0x904 set, +0xa5c == 1): gr103 is not touched.
        let gui = manager(Layout::GrSyswin2);
        // SAFETY: the fake GuiManager block of 0xa60 bytes.
        unsafe { ((gui + 0xa5c) as *mut u32).write(1) };
        unsafe { entry(gui, &name, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0) };
        assert_eq!(corners(0), TEAL_PARTS[2].colours, "gr_syswin2's part 44");
        // The live resources through the global; a null name is passed on.
        assert!(live::live_gui().is_some());
        unsafe { entry(gui, core::ptr::null(), 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0) };
        assert_eq!(calls().len(), 2);
        unit.release();
        live::clear();
        assert!(live::live_gui().is_none());
    }

    #[test]
    fn the_banner_detours_skin_then_call_the_original() {
        let _one = super::SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let unit = owner();
        on_banner(&unit, banners).unwrap();
        let gui = manager(Layout::Gr103);
        type MissionFn = unsafe extern "thiscall" fn(usize, *const u8, i32, i32, i32);
        type SubFn = unsafe extern "thiscall" fn(usize, *const u8, *const u8, f32, i32) -> i32;
        let d = live::detours();
        // SAFETY: the SDK's thiscall detours.
        let (mission, sub): (MissionFn, SubFn) = unsafe {
            (
                core::mem::transmute::<usize, MissionFn>(d[MISSION_TITLE]),
                core::mem::transmute::<usize, SubFn>(d[SUBLOCATION_TITLE]),
            )
        };
        let key = c"$m_ct_round_03";
        unsafe { mission(gui, key.as_ptr().cast(), 1000, 1, 0) };
        assert_eq!(calls(), [vec![gui as u32, key.as_ptr() as u32, 1000, 1, 0]]);
        assert_eq!(corners(2), MISSION_PARTS[0].colours);
        let (t, s) = (c"$m_ct_card_lin", c"$m_ct_card_lin_sub");
        let r = unsafe { sub(gui, t.as_ptr().cast(), s.as_ptr().cast(), 2.5, 1) };
        assert_eq!(r, -2);
        assert_eq!(
            calls(),
            [vec![
                gui as u32,
                t.as_ptr() as u32,
                s.as_ptr() as u32,
                2.5f32.to_bits(),
                1
            ]]
        );
        assert_eq!(corners(3), CARD_PARTS[0].colours);
        unsafe { mission(gui, c"$mis_title_01".as_ptr().cast(), 1000, 1, 0) };
        assert_eq!(corners(2), AURORA, "a retail banner is retail");
        calls();
        unit.release();
    }

    fn served(key: &[u8], out: &mut TextOut) -> bool {
        key == b"$m_ui_dyn_hello" && out.push_str("Hello")
    }

    #[test]
    fn the_assign_detour_serves_keys_and_passes_the_rest() {
        let _one = super::SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let unit = owner();
        serve_texts(&unit, b"$m_ui_dyn_", served).unwrap();
        type AssignFn = unsafe extern "thiscall" fn(usize, *const u8, i32);
        // SAFETY: the SDK's thiscall detour.
        let assign: AssignFn = unsafe { core::mem::transmute(live::detours()[TEXT_ASSIGN]) };
        unsafe { assign(0x1234, c"$m_ui_dyn_hello".as_ptr().cast(), 0) };
        unsafe { assign(0x1234, c"$m_ct_title".as_ptr().cast(), 0) };
        unsafe { assign(0x1234, c"Potion".as_ptr().cast(), 1) };
        let b = |s: &str| s.bytes().map(u32::from).collect::<Vec<_>>();
        assert_eq!(
            calls(),
            [
                [vec![0x1234, 1], b("Hello")].concat(),
                [vec![0x1234, 0], b("$m_ct_title")].concat(),
                [vec![0x1234, 1], b("Potion")].concat(),
            ]
        );
        unit.release();
    }

    static SHOWN: Mutex<Vec<(usize, usize, i32, u32)>> = Mutex::new(Vec::new());
    extern "C" fn show_mission(key: *const u8, ms: i32) {
        SHOWN.lock().unwrap().push((key as usize, 0, ms, 0));
    }
    extern "C" fn show_sub(title: *const u8, sub: *const u8, one: i32, time: f32) -> i32 {
        SHOWN
            .lock()
            .unwrap()
            .push((title as usize, sub as usize, one, time.to_bits()));
        9
    }

    #[test]
    fn banners_show_through_the_verified_functions() {
        let _one = super::SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        live::clear();
        assert!(!show_mission_title(c"$m_ct_round_01", 1000), "not opened");
        assert_eq!(show_sublocation_title(c"$t", c"$s", 0.0), None);
        SHOW_MISSION.store(
            show_mission as extern "C" fn(*const u8, i32) as usize,
            Ordering::Release,
        );
        SHOW_SUBLOCATION.store(
            show_sub as extern "C" fn(*const u8, *const u8, i32, f32) -> i32 as usize,
            Ordering::Release,
        );
        let (k, t, s) = (c"$m_ct_round_01", c"$t", c"$s");
        assert!(show_mission_title(k, 1000));
        assert_eq!(show_sublocation_title(t, s, 1.5), Some(9));
        assert_eq!(
            *SHOWN.lock().unwrap(),
            [
                (k.as_ptr() as usize, 0, 1000, 0),
                (
                    t.as_ptr() as usize,
                    s.as_ptr() as usize,
                    1,
                    1.5f32.to_bits()
                ),
            ]
        );
        live::clear();
    }

    #[test]
    fn open_prepares_the_live_addresses() {
        let _one = super::SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let fake = crate::testing::FakeHost::new(GAME_XIII);
        let r = in_init(&fake, |init| {
            open(init, &retail_code(), &FakeMemory::default(), &[])
        });
        assert_eq!(r, Ok(vec![]));
        let base = fake_base(&fake);
        assert_eq!(GUI_MANAGER.load(Ordering::Acquire), base + 0x0242_6a4c);
        assert_eq!(FIND_PART.load(Ordering::Acquire), base + 0x0060_f790);
        // A failed open forgets them again.
        let r = in_init(&fake, |init| {
            open(
                init,
                &crate::testing::FakeImage::new(),
                &FakeMemory::default(),
                &[],
            )
        });
        assert!(r.is_err());
        assert_eq!(GUI_MANAGER.load(Ordering::Acquire), 0);
        // Shutdown with a live GuiManager restores through it.
        let unit = owner();
        on_window(&unit, crucible).unwrap();
        let gui = manager(Layout::Gr103);
        // SAFETY: the SDK's thiscall detour.
        let entry: WindowFn = unsafe { core::mem::transmute(live::detours()[WINDOW_OPEN]) };
        unsafe {
            entry(
                gui,
                &name16(b"$m_ct_title"),
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
            )
        };
        calls();
        assert_eq!(corners(0), TEAL_PARTS[0].colours);
        // SAFETY: a complete fake context.
        let host = unsafe { crate::host::Host::from_raw(fake.context()) }.unwrap();
        close(&host, &unit);
        assert_eq!(corners(0), GLASS);
        assert_eq!(GUI_MANAGER.load(Ordering::Acquire), 0);
    }

    fn fake_base(fake: &crate::testing::FakeHost) -> usize {
        // SAFETY: a complete fake context.
        unsafe { crate::host::Host::from_raw(fake.context()) }
            .unwrap()
            .image()
            .base
    }
}
