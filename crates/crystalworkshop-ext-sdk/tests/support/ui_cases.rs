// Shared UI layer cases: the unit tests (`src/ui_tests.rs`, through
// `include!`) and the Cucumber steps (`tests/steps/hub.rs`) run each one.
use core::cell::Cell;
use core::ffi::CStr;
use core::sync::atomic::{AtomicUsize, Ordering};
use crystalworkshop_ext_sdk::abi::{GAME_LR, GAME_XIII, GAME_XIII_2};
use crystalworkshop_ext_sdk::host::Host;
use crystalworkshop_ext_sdk::hub::{Hub, HubError, Point, Role, Unit};
use crystalworkshop_ext_sdk::image::Image;
use crystalworkshop_ext_sdk::sites::{self, Problem, Site, SiteKind};
use crystalworkshop_ext_sdk::testing::{
    BannerCall, FakeBanners, FakeGui, FakeHost, FakeImage, FakeMemory, retail,
};
use crystalworkshop_ext_sdk::ui::profiles::{
    self, MISSION_TITLE, SUBLOCATION_TITLE, TEXT_ASSIGN, WINDOW_OPEN, XIII,
};
use crystalworkshop_ext_sdk::ui::*;
use crystalworkshop_ext_sdk::unit::{Init, run_init};

pub const CASES: &[(&str, fn())] = &[
    (
        "names_match_on_their_sixteen_bytes",
        names_match_on_their_sixteen_bytes,
    ),
    (
        "recolour_keeps_alpha_and_relative_brightness",
        recolour_keeps_alpha_and_relative_brightness,
    ),
    (
        "the_profile_is_verified_for_xiii_only",
        the_profile_is_verified_for_xiii_only,
    ),
    (
        "two_units_skin_their_own_windows_and_a_third_stays_retail",
        two_units_skin_their_own_windows_and_a_third_stays_retail,
    ),
    (
        "the_first_registered_skin_wins_for_one_name",
        the_first_registered_skin_wins_for_one_name,
    ),
    (
        "the_syswin2_predicate_picks_the_layout",
        the_syswin2_predicate_picks_the_layout,
    ),
    (
        "another_mods_colours_are_never_overwritten",
        another_mods_colours_are_never_overwritten,
    ),
    ("the_painter_has_bounded_room", the_painter_has_bounded_room),
    (
        "banner_skins_follow_the_banner_key",
        banner_skins_follow_the_banner_key,
    ),
    (
        "banners_can_be_shown_from_native_code",
        banners_can_be_shown_from_native_code,
    ),
    (
        "served_keys_get_the_units_text",
        served_keys_get_the_units_text,
    ),
    (
        "served_prefixes_never_overlap",
        served_prefixes_never_overlap,
    ),
    (
        "open_installs_the_points_once_and_a_second_unit_chains",
        open_installs_the_points_once_and_a_second_unit_chains,
    ),
    (
        "install_fails_closed_on_another_build",
        install_fails_closed_on_another_build,
    ),
    (
        "the_live_layer_matches_target",
        the_live_layer_matches_target,
    ),
    ("records_and_errors_read_well", records_and_errors_read_well),
];

pub const BASE: usize = 0x40_0000;
pub const IMAGE: Image = Image {
    base: BASE,
    size: 0x100_0000,
};
pub const A: usize = 0x1000_0000;
pub const B: usize = 0x2000_0000;
pub const C: usize = 0x3000_0000;

pub fn pin() -> bool {
    true
}

/// Three units over one fresh hub.
pub fn units() -> (Unit, Unit, Unit) {
    let t: &'static Hub = Box::leak(Box::new(Hub::new()));
    (
        Unit::new(t, A, GAME_XIII, pin),
        Unit::new(t, B, GAME_XIII, pin),
        Unit::new(t, C, GAME_XIII, pin),
    )
}

/// The XIII image with every UI site at its retail bytes.
pub fn retail_code() -> FakeImage {
    let points = XIII.points.map(|p| p.site);
    FakeImage::with(&[XIII.sites, &points])
}

/// `unit` owns the points of `which` (claimed over retail bytes).
pub fn own(unit: &Unit, which: &[usize]) {
    let code = retail_code();
    for &i in which {
        unit.claim(&XIII.points[i], IMAGE, &code, &FakeMemory::default())
            .unwrap()
            .commit(0x1000_1000 + i, 0xaaaa)
            .unwrap();
    }
}

/// A MinHook-style `jmp detour` at `rva`.
pub fn hooked(code: &FakeImage, rva: u32, detour: usize) {
    let at = BASE + rva as usize;
    let rel = (detour as u32).wrapping_sub(at as u32 + 5);
    let mut jmp = [0xe9, 0, 0, 0, 0];
    jmp[1..].copy_from_slice(&rel.to_le_bytes());
    code.put(rva, &jmp);
}

/// Run `f` in an init scope over `host`; returns its result.
pub fn in_init<R>(host: &FakeHost, f: impl FnOnce(&Init) -> R) -> R {
    let out = Cell::new(None);
    // SAFETY: a complete fake context.
    unsafe {
        run_init(host.context(), |init| {
            out.set(Some(f(init)));
            Ok(())
        })
    };
    out.take().unwrap()
}

pub const SYSWIN: [u8; 16] = name16(b"syswin_parts");
pub const GLASS: [u32; 4] = [0xdc00_1020, 0xdc20_6080, 0xff00_1020, 0xdc20_6080];
pub const RIM: [u32; 4] = [0xff80_8080; 4];
pub const AURORA: [u32; 4] = [0xffff_ffff, 0xff40_4040, 0xffff_ffff, 0xff40_4040];
pub const RULE: [u32; 4] = [0xb480_8080; 4];
pub const TEAL_RGB: [u8; 3] = [129, 194, 188];
pub const RED_RGB: [u8; 3] = [173, 60, 56];

pub const fn part(layout: Layout, id: u32, retail: [u32; 4], rgb: [u8; 3]) -> PartColours {
    PartColours::new(
        layout,
        id,
        2,
        SYSWIN,
        [0, 0, 64, 64],
        retail,
        recolour(retail, rgb),
    )
}

pub static TEAL_PARTS: [PartColours; 3] = [
    part(Layout::Gr103, 44, GLASS, TEAL_RGB),
    part(Layout::Gr103, 48, RIM, TEAL_RGB),
    part(Layout::GrSyswin2, 44, GLASS, TEAL_RGB),
];
pub static TEAL: Skin = Skin::new(&TEAL_PARTS);
pub static RED_PARTS: [PartColours; 2] = [
    part(Layout::Gr103, 44, GLASS, RED_RGB),
    part(Layout::Gr103, 49, RIM, RED_RGB),
];
pub static RED: Skin = Skin::new(&RED_PARTS);
pub static MISSION_PARTS: [PartColours; 1] = [part(Layout::GrMission3, 5, AURORA, [64, 128, 102])];
pub static MISSION: Skin = Skin::new(&MISSION_PARTS);
pub static CARD_PARTS: [PartColours; 1] = [part(Layout::GrSublocation, 258, RULE, [113, 202, 219])];
pub static CARD: Skin = Skin::new(&CARD_PARTS);

pub fn crucible(o: &WindowOpen) -> Option<&'static Skin> {
    o.starts_with(b"$m_ct_").then_some(&TEAL)
}
pub fn shop(o: &WindowOpen) -> Option<&'static Skin> {
    o.starts_with(b"$m_shop_").then_some(&RED)
}
pub fn rival(o: &WindowOpen) -> Option<&'static Skin> {
    o.is(b"$m_ct_title").then_some(&RED)
}
pub fn panics(_: &WindowOpen) -> Option<&'static Skin> {
    panic!("resolver bug")
}
pub fn banners(b: &BannerOpen) -> Option<&'static Skin> {
    match b.kind() {
        Some(BannerKind::Mission) if b.title().starts_with(b"$m_ct_round_") => Some(&MISSION),
        Some(BannerKind::SubLocation) if b.title().starts_with(b"$m_ct_card_") => Some(&CARD),
        _ => None,
    }
}

pub fn gui_all() -> FakeGui {
    FakeGui::retail(&[&TEAL, &RED, &MISSION, &CARD])
}

pub fn window(unit: &Unit, gui: &FakeGui, painter: &Painter, name: &[u8]) -> Outcome {
    window_open(unit, gui, painter, name16(name))
}

pub fn names_match_on_their_sixteen_bytes() {
    let w = WindowOpen::new(name16(b"$m_ct_coli_title"), Layout::Gr103);
    assert_eq!(w.name(), b"$m_ct_coli_title");
    assert_eq!(w.name().len(), 16, "a 16-byte name has no NUL");
    assert!(w.is(b"$m_ct_coli_title"));
    assert!(w.is(b"$m_ct_coli_title_long"), "a longer key is cut at 16");
    assert!(!w.is(b"$m_ct_coli"));
    assert!(w.starts_with(b"$m_ct_"));
    assert!(w.is_key());
    assert_eq!(w.layout(), Some(Layout::Gr103));
    let about = WindowOpen::new(name16(b"$m_ct_about"), Layout::GrSyswin2);
    assert!(about.is(b"$m_ct_about"));
    assert!(!about.is(b"$m_ct_about2"));
    assert_eq!(about.layout(), Some(Layout::GrSyswin2));
    let item = WindowOpen::new(name16(b"Potion x2"), Layout::Gr103);
    assert!(!item.is_key(), "the item-get window is named by its text");
    assert_eq!(name16(b"0123456789abcdefXYZ"), *b"0123456789abcdef");
    assert_eq!(name_bytes(&[0; 16]), b"");
    assert_eq!(name_bytes(&name16(b"ab")), b"ab");
}

pub fn recolour_keeps_alpha_and_relative_brightness() {
    const TEAL_GLASS: [u32; 4] = recolour(GLASS, TEAL_RGB);
    assert_eq!(
        TEAL_GLASS,
        [0xdc20_312f, 0xdc81_c2bc, 0xff20_312f, 0xdc81_c2bc],
        "the brightest corners get the hue, the dark ones a quarter of it"
    );
    let table: [([u32; 4], [u8; 3], [u32; 4]); 5] = [
        // gr103 part 45 (gloss): transparent corners stay 0.
        (
            [0x60ff_ffff, 0, 0x60ff_ffff, 0],
            TEAL_RGB,
            [0x6081_c2bc, 0, 0x6081_c2bc, 0],
        ),
        // part 46 (shadow).
        (
            [0, 0x7800_2040, 0, 0x7800_2040],
            TEAL_RGB,
            [0, 0x7881_c2bc, 0, 0x7881_c2bc],
        ),
        // part 48 (rim).
        (RIM, RED_RGB, [0xffad_3c38; 4]),
        // part 50 (scroll): alpha 00 and 80 kept.
        (
            [0x0010_4040, 0x8010_4040, 0x0010_4040, 0x8010_4040],
            RED_RGB,
            [0x00ad_3c38, 0x80ad_3c38, 0x00ad_3c38, 0x80ad_3c38],
        ),
        // all black: nothing to scale.
        ([0xff00_0000; 4], TEAL_RGB, [0xff00_0000; 4]),
    ];
    for (retail, rgb, expected) in table {
        assert_eq!(recolour(retail, rgb), expected, "{retail:08x?}");
    }
}

pub fn the_profile_is_verified_for_xiii_only() {
    let p = profile(GAME_XIII).unwrap();
    assert_eq!(p.game, GAME_XIII);
    assert_eq!(p.points.map(|p| p.id), profiles::POINTS);
    assert_eq!(
        p.points.map(|p| p.site.rva),
        [0x004e_f490, 0x004e_c1a0, 0x004e_f800, 0x004f_c870]
    );
    for point in &p.points {
        assert_eq!(point.site.kind, SiteKind::Hook);
        assert_eq!(&point.site.bytes[..3], [0x55, 0x8b, 0xec]);
    }
    assert_eq!(p.gui_manager, 0x0242_6a4c);
    assert_eq!(
        (p.find_part, p.show_mission_title, p.show_sublocation_title),
        (0x0060_f790, 0x004d_f680, 0x004d_b1a0)
    );
    assert!(sites::passes(
        p.sites,
        IMAGE,
        &retail_code(),
        &FakeMemory::default()
    ));
    assert!(
        profile(GAME_XIII_2).is_none(),
        "named slot: not yet located"
    );
    assert!(profile(GAME_LR).is_none(), "named slot: not yet located");
    assert!(profile(99).is_none());
    assert_eq!(
        Layout::ALL.map(|l| (l.name(), l.offset())),
        [
            ("gr103", 0x86c),
            ("gr_naviicon", 0x89c),
            ("gr_sublocation", 0x8f0),
            ("gr_mission3", 0x8f8),
            ("gr_syswin2", 0x904)
        ]
    );
    assert_eq!(Layout::from_slot(40), Some(Layout::GrSyswin2));
    assert_eq!(Layout::from_slot(3), None);
    assert_eq!(profiles::index(points::UI_TEXT_ASSIGN), Some(TEXT_ASSIGN));
    assert_eq!(profiles::index(points::GATEWAY), None);
}

pub fn two_units_skin_their_own_windows_and_a_third_stays_retail() {
    let (a, b, _) = units();
    own(&a, &[WINDOW_OPEN]);
    on_window(&a, crucible).unwrap();
    on_window(&b, shop).unwrap();
    let (gui, painter) = (gui_all(), Painter::new());
    // Unit A's window: its gr103 and gr_syswin2 parts.
    let o = window(&a, &gui, &painter, b"$m_ct_title");
    assert_eq!(
        o,
        Outcome {
            written: 3,
            ..Outcome::default()
        }
    );
    assert_eq!(gui.corners(Layout::Gr103, 44), Some(TEAL_PARTS[0].colours));
    assert_eq!(gui.corners(Layout::Gr103, 48), Some(TEAL_PARTS[1].colours));
    assert_eq!(
        gui.corners(Layout::GrSyswin2, 44),
        Some(TEAL_PARTS[2].colours)
    );
    assert_eq!(gui.corners(Layout::Gr103, 49), Some(RIM), "not A's part");
    assert_eq!(painter.len(), 3);
    // The same window again: nothing to write.
    let o = window(&a, &gui, &painter, b"$m_ct_title");
    assert_eq!((o.already, o.written), (3, 0));
    // Unit B's window: B's parts; A's other parts get retail back.
    let o = window(&b, &gui, &painter, b"$m_shop_items");
    assert_eq!(
        o,
        Outcome {
            written: 2,
            restored: 2,
            ..Outcome::default()
        }
    );
    assert_eq!(gui.corners(Layout::Gr103, 44), Some(RED_PARTS[0].colours));
    assert_eq!(gui.corners(Layout::Gr103, 49), Some(RED_PARTS[1].colours));
    assert_eq!(gui.corners(Layout::Gr103, 48), Some(RIM));
    assert_eq!(gui.corners(Layout::GrSyswin2, 44), Some(GLASS));
    // A third, retail window: every painted part is retail again.
    let o = window(&a, &gui, &painter, b"$m_res_fl_msc02");
    assert_eq!(
        o,
        Outcome {
            restored: 2,
            ..Outcome::default()
        }
    );
    assert_eq!(gui.corners(Layout::Gr103, 44), Some(GLASS));
    assert_eq!(gui.corners(Layout::Gr103, 49), Some(RIM));
    assert!(painter.is_empty());
    let o = window(&a, &gui, &painter, b"$m_res_fl_msc02");
    assert_eq!(o, Outcome::default(), "retail stays retail, no write");
}

pub fn the_first_registered_skin_wins_for_one_name() {
    let (a, b, _) = units();
    own(&a, &[WINDOW_OPEN]);
    // B registers first: its skin wins for the name both answer.
    on_window(&b, rival).unwrap();
    on_window(&a, crucible).unwrap();
    let (gui, painter) = (gui_all(), Painter::new());
    window(&a, &gui, &painter, b"$m_ct_title");
    assert_eq!(gui.corners(Layout::Gr103, 44), Some(RED_PARTS[0].colours));
    window(&a, &gui, &painter, b"$m_ct_about");
    assert_eq!(gui.corners(Layout::Gr103, 44), Some(TEAL_PARTS[0].colours));
    // B leaves: A answers the name now.
    assert_eq!(b.release().subscribers, 1);
    window(&a, &gui, &painter, b"$m_ct_title");
    assert_eq!(gui.corners(Layout::Gr103, 44), Some(TEAL_PARTS[0].colours));
    // A resolver that panics is skipped.
    let (a, b, _) = units();
    own(&a, &[WINDOW_OPEN]);
    on_window(&b, panics).unwrap();
    on_window(&a, crucible).unwrap();
    window(&a, &gui, &painter, b"$m_ct_title");
    assert_eq!(gui.corners(Layout::Gr103, 44), Some(TEAL_PARTS[0].colours));
    // A null or short record is not read.
    // SAFETY: the dispatch checks the pointer.
    assert_eq!(
        unsafe { a.offer(points::UI_WINDOW_OPEN, 0, core::ptr::null()) },
        None
    );
    let zeros = [0usize; 16];
    // SAFETY: a readable record of size 0 (another SDK's, too short).
    assert_eq!(
        unsafe { a.offer(points::UI_WINDOW_OPEN, 0, zeros.as_ptr().cast()) },
        None
    );
    // Resolvers need the point's owner.
    let (_, _, c) = units();
    assert_eq!(
        on_window(&c, crucible),
        Err(HubError::NotInstalled(points::UI_WINDOW_OPEN))
    );
}

thread_local! {
    static SEEN: Cell<Option<Layout>> = const { Cell::new(None) };
}

fn seen(o: &WindowOpen) -> Option<&'static Skin> {
    SEEN.with(|s| s.set(o.layout()));
    None
}

pub fn the_syswin2_predicate_picks_the_layout() {
    let (a, _, _) = units();
    own(&a, &[WINDOW_OPEN]);
    on_window(&a, seen).unwrap();
    on_window(&a, crucible).unwrap();
    let (gui, painter) = (gui_all(), Painter::new());
    gui.set_syswin2(true);
    window(&a, &gui, &painter, b"$m_ct_title");
    assert_eq!(SEEN.with(Cell::get), Some(Layout::GrSyswin2));
    assert_eq!(
        gui.corners(Layout::GrSyswin2, 44),
        Some(TEAL_PARTS[2].colours)
    );
    gui.set_syswin2(false);
    window(&a, &gui, &painter, b"$m_ct_title");
    assert_eq!(SEEN.with(Cell::get), Some(Layout::Gr103));
}

pub fn another_mods_colours_are_never_overwritten() {
    let (a, _, _) = units();
    own(&a, &[WINDOW_OPEN]);
    on_window(&a, crucible).unwrap();
    let (gui, painter) = (gui_all(), Painter::new());
    // Another mod's rim colours.
    gui.set(Layout::Gr103, 48, [0xff11_2233; 4]);
    let o = window(&a, &gui, &painter, b"$m_ct_title");
    assert_eq!((o.written, o.foreign), (2, 1));
    assert_eq!(gui.corners(Layout::Gr103, 48), Some([0xff11_2233; 4]));
    assert!(
        gui.logged("crystalworkshop-ext-sdk ui: gr103 part 48: changed by another mod, untouched")
    );
    // Another mod changes a part the layer wrote: retail is not forced back.
    gui.set(Layout::Gr103, 44, [0xff44_5566; 4]);
    let o = window(&a, &gui, &painter, b"$m_res_fl_msc02");
    assert_eq!((o.restored, o.foreign), (1, 1));
    assert_eq!(gui.corners(Layout::Gr103, 44), Some([0xff44_5566; 4]));
    assert!(gui.logged("gr103 part 44: changed by another mod, left as it is"));
    assert!(painter.is_empty());
    // ... nor is a skin painted over them later.
    let o = window(&a, &gui, &painter, b"$m_ct_title");
    assert_eq!((o.written, o.foreign), (1, 2));
    assert_eq!(gui.corners(Layout::Gr103, 44), Some([0xff44_5566; 4]));
    // A part that is not the retail one (another texture) stays untouched.
    let mut other = retail(&TEAL_PARTS[0]);
    other.texture = name16(b"other_parts");
    gui.add(Layout::Gr103, other);
    let o = window(&a, &gui, &painter, b"$m_ct_title");
    assert_eq!(o.foreign, 2);
    assert!(gui.logged("gr103 part 44: not the retail part, untouched"));
    // A layout that is not loaded: nothing to paint there.
    gui.unload(Layout::GrSyswin2);
    let o = window(&a, &gui, &painter, b"$m_ct_title");
    assert_eq!(o.missing, 1);
    // ... and a painted part whose layout went away is forgotten.
    let (gui, painter) = (gui_all(), Painter::new());
    window(&a, &gui, &painter, b"$m_ct_title");
    gui.unload(Layout::GrSyswin2);
    let o = window(&a, &gui, &painter, b"$m_res_fl_msc02");
    assert_eq!(o.restored, 2);
    assert!(painter.is_empty());
}

const fn many() -> [PartColours; PAINTED + 1] {
    let mut out = [part(Layout::Gr103, 0, GLASS, TEAL_RGB); PAINTED + 1];
    let mut i = 0;
    while i < out.len() {
        out[i].part = 100 + i as u32;
        i += 1;
    }
    out
}
pub static MANY_PARTS: [PartColours; PAINTED + 1] = many();
pub static MANY: Skin = Skin::new(&MANY_PARTS);
pub static ODD_PARTS: [PartColours; 1] = [PartColours {
    layout: 3,
    ..part(Layout::Gr103, 44, GLASS, TEAL_RGB)
}];
pub static ODD: Skin = Skin::new(&ODD_PARTS);

pub fn the_painter_has_bounded_room() {
    let (gui, painter) = (FakeGui::retail(&[&MANY]), Painter::default());
    let o = paint(&gui, &painter, &WINDOW_LAYOUTS, Some(&MANY));
    assert_eq!((o.written, o.missing), (PAINTED as u32, 1));
    assert!(gui.logged("no room to remember it, untouched"));
    assert_eq!(painter.len(), PAINTED);
    assert_eq!(restore(&gui, &painter).restored, PAINTED as u32);
    assert!(painter.is_empty());
    // A part of a slot this SDK does not know is skipped.
    assert_eq!(ODD.parts()[0].layout(), None);
    assert_eq!(
        paint(&gui, &painter, &Layout::ALL, Some(&ODD)),
        Outcome::default()
    );
    // A layout outside the scope is left alone.
    let gui = gui_all();
    assert_eq!(
        paint(&gui, &painter, &[Layout::GrMission3], Some(&TEAL)),
        Outcome::default()
    );
    assert_eq!(gui.writes(), 0);
}

pub fn banner_skins_follow_the_banner_key() {
    let (a, _, _) = units();
    own(&a, &[WINDOW_OPEN, MISSION_TITLE, SUBLOCATION_TITLE]);
    on_banner(&a, banners).unwrap();
    on_window(&a, crucible).unwrap();
    let (gui, painter) = (gui_all(), Painter::new());
    let banner = |kind, title: Option<&CStr>, sub: Option<&CStr>| {
        let p = |s: Option<&CStr>| s.map_or(core::ptr::null(), |s| s.as_ptr().cast());
        // SAFETY: NUL-terminated literals or null.
        unsafe { banner_open(&a, &gui, &painter, kind, p(title), p(sub)) }
    };
    // A Crucible round banner.
    let o = banner(BannerKind::Mission, Some(c"$m_ct_round_03"), None);
    assert_eq!(o.written, 1);
    assert_eq!(
        gui.corners(Layout::GrMission3, 5),
        Some(MISSION_PARTS[0].colours)
    );
    // A window changes window layouts only.
    window(&a, &gui, &painter, b"$m_res_fl_msc02");
    assert_eq!(
        gui.corners(Layout::GrMission3, 5),
        Some(MISSION_PARTS[0].colours)
    );
    // A retail mission banner (script or native caller): retail.
    let o = banner(BannerKind::Mission, Some(c"$mis_title_01"), None);
    assert_eq!(o.restored, 1);
    assert_eq!(gui.corners(Layout::GrMission3, 5), Some(AURORA));
    // The title card.
    let o = banner(
        BannerKind::SubLocation,
        Some(c"$m_ct_card_lin"),
        Some(c"$m_ct_card_lin_sub"),
    );
    assert_eq!(o.written, 1);
    assert_eq!(
        gui.corners(Layout::GrSublocation, 258),
        Some(CARD_PARTS[0].colours)
    );
    let o = banner(BannerKind::SubLocation, Some(c"$z105_title"), None);
    assert_eq!(o.restored, 1);
    assert_eq!(gui.corners(Layout::GrSublocation, 258), Some(RULE));
    // A banner with no text is retail.
    assert_eq!(banner(BannerKind::Mission, None, None), Outcome::default());
    // The resolver's view.
    let b = BannerOpen::new(BannerKind::SubLocation, c"$m_ct_card_etr", Some(c"$sub"));
    assert_eq!(
        (b.kind(), b.title(), b.subtitle()),
        (
            Some(BannerKind::SubLocation),
            &b"$m_ct_card_etr"[..],
            &b"$sub"[..]
        )
    );
    let m = BannerOpen::new(BannerKind::Mission, c"$m", None);
    assert_eq!(m.subtitle(), b"");
    assert_eq!(BannerKind::Mission.layout(), Layout::GrMission3);
    assert_eq!(
        BannerKind::SubLocation.point(),
        points::UI_SUBLOCATION_TITLE
    );
    // SAFETY: the dispatch checks the pointer.
    assert_eq!(
        unsafe { a.offer(points::UI_MISSION_TITLE, 0, core::ptr::null()) },
        None
    );
    let zeros = [0usize; 16];
    // SAFETY: a readable record of size 0.
    assert_eq!(
        unsafe { a.offer(points::UI_MISSION_TITLE, 0, zeros.as_ptr().cast()) },
        None
    );
    // Banner resolvers need both banner points: nothing stays registered.
    let (b, _, _) = units();
    own(&b, &[MISSION_TITLE]);
    assert_eq!(
        on_banner(&b, banners),
        Err(HubError::NotInstalled(points::UI_SUBLOCATION_TITLE))
    );
    assert!(b.subscribers(points::UI_MISSION_TITLE).unwrap().is_empty());
}

pub fn banners_can_be_shown_from_native_code() {
    let calls = FakeBanners::default();
    assert!(show_mission_title_with(&calls, c"$m_ct_round_03", 1000));
    assert_eq!(
        show_sublocation_title_with(&calls, c"$m_ct_card_lin", c"$m_ct_card_lin_sub", 0.0),
        Some(7)
    );
    assert_eq!(
        show_sublocation_title_with(&calls, c"$m_ct_card_bhu", c"$m_ct_card_bhu_sub", 3.0),
        Some(-2),
        "a timed card"
    );
    assert_eq!(
        *calls.calls.borrow(),
        [
            BannerCall::Mission("$m_ct_round_03".into(), 1000),
            BannerCall::SubLocation("$m_ct_card_lin".into(), "$m_ct_card_lin_sub".into(), 1, 0.0),
            BannerCall::SubLocation("$m_ct_card_bhu".into(), "$m_ct_card_bhu_sub".into(), 1, 3.0),
        ]
    );
    assert!(!show_mission_title_with(&calls, c"", 1000), "no key");
    assert_eq!(show_sublocation_title_with(&calls, c"", c"$s", 0.0), None);
    let off = FakeBanners {
        available: false,
        ..FakeBanners::default()
    };
    assert!(!show_mission_title_with(&off, c"$m", 1000));
    assert_eq!(show_sublocation_title_with(&off, c"$t", c"$s", 0.0), None);
    assert!(off.calls.borrow().is_empty());
}

thread_local! {
    static NESTED: Cell<Option<(Unit, &'static Ring)>> = const { Cell::new(None) };
}

fn assign(unit: &Unit, ring: &Ring, source: &CStr, formatted: i32) -> (*const u8, i32) {
    // SAFETY: a NUL-terminated literal.
    unsafe { text_assign(unit, ring, source.as_ptr().cast(), formatted) }
}

fn text_at(at: *const u8) -> Vec<u8> {
    // SAFETY: the ring buffers are NUL-terminated.
    unsafe { CStr::from_ptr(at.cast()) }.to_bytes().to_vec()
}

pub fn dyn_texts(key: &[u8], out: &mut TextOut) -> bool {
    match key {
        b"$m_ct_dyn_round" => out.push_str("Round 3 of 10"),
        b"$m_ct_dyn_font" => {
            out.push(&[0x81, 0x40, 0x41]);
            out.font_bytes();
            true
        }
        b"$m_ct_dyn_long" => {
            assert!(!out.push_str(&"é".repeat(600)), "cut at the buffer end");
            assert!(!out.push(b"more"), "full");
            true
        }
        b"$m_ct_dyn_nul" => {
            assert!(!out.push(b"ab\0cd"), "cut at the NUL");
            true
        }
        b"$m_ct_dyn_nest" => {
            let (unit, ring) = NESTED.with(Cell::get).unwrap();
            let src = c"$m_ct_dyn_round";
            let inner = assign(&unit, ring, src, 0);
            assert_eq!(inner, (src.as_ptr().cast(), 0), "nested: retail");
            out.push_str("outer")
        }
        b"$m_ct_dyn_panic" => panic!("provider bug"),
        _ => {
            out.push_str("half");
            false
        }
    }
}

pub fn records(key: &[u8], out: &mut TextOut) -> bool {
    out.push(b"Record: ");
    out.push(&key[7..]);
    assert_eq!(out.as_bytes(), [b"Record: ", &key[7..]].concat());
    true
}

pub fn served_keys_get_the_units_text() {
    let (a, b, _) = units();
    own(&a, &[TEXT_ASSIGN]);
    serve_texts(&a, b"$m_ct_dyn_", dyn_texts).unwrap();
    serve_texts(&b, b"$m_rec_", records).unwrap();
    let ring: &'static Ring = Box::leak(Box::new(Ring::new()));
    // Unformatted and formatted callers: the served text is UTF-8, so the
    // game converts it (formatted = 1).
    let src = c"$m_ct_dyn_round";
    for formatted in [0, 1] {
        let (at, f) = assign(&a, ring, src, formatted);
        assert_ne!(at, src.as_ptr().cast());
        assert_eq!((text_at(at), f), (b"Round 3 of 10".to_vec(), 1));
    }
    // Font bytes are copied as they are (formatted = 0).
    let (at, f) = assign(&a, ring, c"$m_ct_dyn_font", 1);
    assert_eq!((text_at(at), f), (vec![0x81, 0x40, 0x41], 0));
    // Another unit's prefix, through the same owner.
    let (at, f) = assign(&b, ring, c"$m_rec_page1", 0);
    assert_eq!((text_at(at), f), (b"Record: page1".to_vec(), 1));
    // Everything else reaches the game byte for byte.
    for (src, formatted) in [
        (c"$m_ct_dyn_none", 0),
        (c"$m_ct_dyn_panic", 1),
        (c"$m_ct_title", 0),
        (c"$m_ct_title", 1),
        (c"Potion", 1),
        (c"", 0),
    ] {
        assert_eq!(
            assign(&a, ring, src, formatted),
            (src.as_ptr().cast(), formatted),
            "{src:?}"
        );
    }
    // SAFETY: null is accepted.
    let null = unsafe { text_assign(&a, ring, core::ptr::null(), 1) };
    assert_eq!(null, (core::ptr::null(), 1));
    let long = [b'$'; MAX_KEY + 1];
    let long = CStr::from_bytes_with_nul(&[&long[..], b"\0"].concat())
        .unwrap()
        .to_owned();
    assert_eq!(
        assign(&a, ring, &long, 0).0,
        long.as_ptr().cast(),
        "too long: retail"
    );
    // Long texts are cut at a character boundary; NULs end the text.
    let (at, _) = assign(&a, ring, c"$m_ct_dyn_long", 0);
    let text = text_at(at);
    assert_eq!(
        text.len(),
        TEXT_CAP - 1,
        "511 two-byte characters, then one byte of \"more\""
    );
    assert_eq!(text.last(), Some(&b'm'));
    assert!(core::str::from_utf8(&text).is_ok());
    let (at, _) = assign(&a, ring, c"$m_ct_dyn_nul", 0);
    assert_eq!(text_at(at), b"ab");
    // A provider that assigns a text itself gets retail for the inner one.
    NESTED.with(|n| n.set(Some((a, ring))));
    let (at, _) = assign(&a, ring, c"$m_ct_dyn_nest", 0);
    assert_eq!(text_at(at), b"outer");
    // The ring: a buffer is not reused within the next RING - 1 hits.
    let first = assign(&a, ring, src, 0).0;
    let mut seen = vec![first];
    for _ in 1..RING {
        let at = assign(&b, ring, c"$m_rec_x", 0).0;
        assert!(!seen.contains(&at));
        seen.push(at);
    }
    assert_eq!(text_at(first), b"Round 3 of 10", "intact after 7 more hits");
    assert_eq!(assign(&a, ring, src, 0).0, first, "then reused");
    // A null record is not read.
    // SAFETY: the dispatch checks the pointer.
    assert_eq!(
        unsafe { a.offer(points::UI_TEXT_ASSIGN, 0, core::ptr::null()) },
        None
    );
    let zeros = [0usize; 16];
    // SAFETY: a readable record of size 0.
    assert_eq!(
        unsafe { a.offer(points::UI_TEXT_ASSIGN, 0, zeros.as_ptr().cast()) },
        None
    );
}

pub fn served_prefixes_never_overlap() {
    let (a, b, _) = units();
    own(&a, &[TEXT_ASSIGN]);
    serve_texts(&a, b"$m_ct_dyn_", dyn_texts).unwrap();
    assert_eq!(
        serve_texts(&b, b"$m_ct_dyn_x", records),
        Err(ServeError::Overlaps)
    );
    assert_eq!(
        serve_texts(&b, b"$m_ct_", records),
        Err(ServeError::Overlaps)
    );
    assert_eq!(
        serve_texts(&a, b"$m_ct_dyn_", records),
        Err(ServeError::Overlaps)
    );
    serve_texts(&b, b"$m_ct_rec_", records).unwrap();
    // A subscriber whose value is not a served prefix (another SDK's) is
    // neither an overlap nor called.
    unsafe extern "C" fn never(_: *const core::ffi::c_void, _: usize, _: *mut i32) -> i32 {
        0
    }
    let zeros: &'static [usize; 8] = Box::leak(Box::new([0; 8]));
    b.subscribe(
        points::UI_TEXT_ASSIGN,
        0,
        false,
        never,
        zeros.as_ptr() as usize,
    )
    .unwrap();
    serve_texts(&b, b"$m_rec2_", records).unwrap();
    for bad in [&b"m_ct_xx"[..], b"$m_c", b"$m_\0abc", &[b'$'; MAX_KEY]] {
        // SAFETY: a test-only leak for the `'static` prefix.
        let bad: &'static [u8] = Box::leak(bad.to_vec().into_boxed_slice());
        assert_eq!(serve_texts(&b, bad, records), Err(ServeError::Prefix));
    }
    let (_, _, c) = units();
    assert_eq!(
        serve_texts(&c, b"$m_new_", records),
        Err(ServeError::Hub(HubError::NotInstalled(
            points::UI_TEXT_ASSIGN
        )))
    );
}

pub fn open_installs_the_points_once_and_a_second_unit_chains() {
    static A_SLOTS: [AtomicUsize; 4] = [const { AtomicUsize::new(0) }; 4];
    static B_SLOTS: [AtomicUsize; 4] = [const { AtomicUsize::new(0) }; 4];
    let fake = FakeHost::new(GAME_XIII);
    let (a, b, _) = units();
    let code = retail_code();
    let mem = FakeMemory::default();
    let detours_a: Detours = [0x1000_1000, 0x1000_2000, 0x1000_3000, 0x1000_4000];
    let roles = in_init(&fake, |init| {
        open_with(
            init,
            &a,
            &code,
            &mem,
            &detours_a,
            &A_SLOTS,
            &profiles::POINTS,
        )
    })
    .unwrap();
    assert_eq!(roles, profiles::POINTS.map(|p| (p, Role::Install)));
    let hooks = FakeHost::hooks();
    assert_eq!(
        hooks
            .iter()
            .map(|h| (h.target, h.detour))
            .collect::<Vec<_>>(),
        (0..4)
            .map(|i| (BASE + XIII.points[i].site.rva as usize, detours_a[i]))
            .collect::<Vec<_>>()
    );
    assert!(hooks.iter().all(|h| h.enabled));
    assert!(A_SLOTS.iter().all(|s| s.load(Ordering::Acquire) != 0));
    assert!(FakeHost::logged("ui: ui.window_open @ 0x008ef490 hooked"));
    assert!(FakeHost::logged("ui: ui.text_assign @ 0x008fc870 hooked"));
    for (point, detour) in XIII.points.iter().zip(detours_a) {
        hooked(&code, point.site.rva, detour);
    }
    // A Crux-style retail check of Assign after the install fails closed.
    let read =
        |rva: u32, out: &mut [u8]| crystalworkshop_ext_sdk::image::Code::read(&code, rva, out);
    assert!(sites::check(&XIII.points[TEXT_ASSIGN].site, IMAGE, &read, &mem).is_err());
    // A second unit only registers (a repeated point counts once).
    let roles = in_init(&fake, |init| {
        open_with(
            init,
            &b,
            &code,
            &mem,
            &[0x2000_1000; 4],
            &B_SLOTS,
            &[points::UI_WINDOW_OPEN, points::UI_WINDOW_OPEN],
        )
    })
    .unwrap();
    assert_eq!(roles, [(points::UI_WINDOW_OPEN, Role::Chained)]);
    assert_eq!(FakeHost::hooks().len(), 4, "no second hook");
    assert!(B_SLOTS.iter().all(|s| s.load(Ordering::Acquire) == 0));
    assert!(FakeHost::logged(
        "ui.window_open chained to the unit at 0x10000000"
    ));
    on_window(&b, shop).unwrap();
    let (gui, painter) = (gui_all(), Painter::new());
    window(&a, &gui, &painter, b"$m_shop_items");
    assert_eq!(painter.len(), 2);
    // Shutdown: the subscriber leaves, then the owner restores and unhooks.
    // SAFETY: a complete fake context.
    let host = unsafe { Host::from_raw(fake.context()) }.unwrap();
    close_with(&host, &b, &gui, &painter);
    assert_eq!((FakeHost::hooks().len(), painter.len()), (4, 2));
    close_with(&host, &a, &gui, &painter);
    assert!(FakeHost::hooks().is_empty());
    assert!(painter.is_empty());
    assert_eq!(gui.corners(Layout::Gr103, 44), Some(GLASS));
    assert!(A_SLOTS.iter().all(|s| s.load(Ordering::Acquire) == 0));
    assert_eq!(a.trampoline(points::UI_WINDOW_OPEN), 0);
    // Only verifying (for the banner calls) hooks nothing.
    let (c, _, _) = units();
    let fake = FakeHost::new(GAME_XIII);
    let roles = in_init(&fake, |init| {
        open_with(init, &c, &retail_code(), &mem, &detours_a, &A_SLOTS, &[])
    });
    assert_eq!(roles, Ok(vec![]));
    assert!(FakeHost::hooks().is_empty());
}

pub fn install_fails_closed_on_another_build() {
    static SLOTS: [AtomicUsize; 4] = [const { AtomicUsize::new(0) }; 4];
    let mem = FakeMemory::default();
    let detours: Detours = [0x1000_1000, 0x1000_2000, 0x1000_3000, 0x1000_4000];
    let open = |game, unit: &Unit, code: &FakeImage, detours: &Detours, wanted: &[u32]| {
        let fake = FakeHost::new(game);
        in_init(&fake, |init| {
            open_with(init, unit, code, &mem, detours, &SLOTS, wanted)
        })
    };
    let (a, b, _) = units();
    // Another build: nothing there.
    let r = open(
        GAME_XIII,
        &a,
        &FakeImage::new(),
        &detours,
        &profiles::POINTS,
    );
    assert_eq!(
        r,
        Err(HubError::Site {
            name: "FindPartPayloadByResourceId (00a0f790)",
            rva: 0x0060_f790,
            problem: Problem::OutsideImage
        })
    );
    assert!(FakeHost::hooks().is_empty());
    assert!(FakeHost::logged("ui: not installed"));
    // One anchor differs.
    let code = retail_code();
    code.put(0x004e_f3e3, &[0x90; 6]);
    let r = open(GAME_XIII, &a, &code, &detours, &profiles::POINTS);
    assert!(
        matches!(
            r,
            Err(HubError::Site {
                rva: 0x004e_f3e3,
                problem: Problem::Bytes,
                ..
            })
        ),
        "{r:?}"
    );
    // Another component's detour at a point: never stacked.
    let code = retail_code();
    hooked(&code, XIII.points[WINDOW_OPEN].site.rva, 0x5000_0000);
    let r = open(GAME_XIII, &a, &code, &detours, &profiles::POINTS);
    assert!(
        matches!(
            r,
            Err(HubError::Site {
                name: "GuiManager_CreateNamedMessageWindow",
                ..
            })
        ),
        "{r:?}"
    );
    assert!(FakeHost::hooks().is_empty());
    assert_eq!(a.record(points::UI_WINDOW_OPEN), Ok(None));
    // Another game, no detour, a point that is not the layer's.
    for (game, wanted, point) in [
        (GAME_XIII_2, &profiles::POINTS[..], points::UI_WINDOW_OPEN),
        (
            GAME_LR,
            &[points::UI_TEXT_ASSIGN][..],
            points::UI_TEXT_ASSIGN,
        ),
        (GAME_XIII_2, &[][..], points::UI_WINDOW_OPEN),
        (GAME_XIII, &[points::GATEWAY][..], points::GATEWAY),
    ] {
        let r = open(game, &a, &retail_code(), &detours, wanted);
        assert_eq!(r, Err(HubError::Unsupported { point, game }));
    }
    let r = open(GAME_XIII, &a, &retail_code(), &[0; 4], &profiles::POINTS);
    assert_eq!(
        r,
        Err(HubError::Unsupported {
            point: points::UI_WINDOW_OPEN,
            game: GAME_XIII
        })
    );
    // The hooks cannot be created: nothing stays hooked or owned.
    let fake = FakeHost::new(GAME_XIII);
    FakeHost::fail_hook_create_at(1);
    let r = in_init(&fake, |init| {
        open_with(
            init,
            &b,
            &retail_code(),
            &mem,
            &detours,
            &SLOTS,
            &profiles::POINTS,
        )
    });
    assert!(matches!(r, Err(HubError::Hook(_))), "{r:?}");
    assert!(FakeHost::hooks().is_empty());
    assert_eq!(b.record(points::UI_WINDOW_OPEN), Ok(None));
    assert!(SLOTS.iter().all(|s| s.load(Ordering::Acquire) == 0));
    // No free point record for the commit: the hook comes off again.
    let (c, d, _) = units();
    const FILLER: &[u8] = &[0x55, 0x8b, 0xec, 0x90, 0x90, 0x90];
    let filler = FakeImage::new();
    filler.put(0x10, FILLER);
    for id in 1..=16u32 {
        let p = Point {
            id,
            site: Site {
                name: "filler",
                rva: 0x10,
                bytes: FILLER,
                kind: SiteKind::Hook,
            },
        };
        d.claim(&p, IMAGE, &filler, &mem)
            .unwrap()
            .commit(0x2000_0000 + id as usize, 0xbbbb)
            .unwrap();
    }
    let r = open(
        GAME_XIII,
        &c,
        &retail_code(),
        &detours,
        &[points::UI_WINDOW_OPEN],
    );
    assert_eq!(r, Err(HubError::Full));
    assert!(FakeHost::hooks().is_empty());
}

pub fn the_live_layer_matches_target() {
    #[cfg(not(all(windows, target_arch = "x86")))]
    {
        // The detours and the banner calls exist only in the 32-bit Windows DLL.
        assert_eq!(detours(), [0; 4]);
        assert!(!show_mission_title(c"$m_ct_round_01", 1000));
        assert_eq!(show_sublocation_title(c"$t", c"$s", 0.0), None);
        let fake = FakeHost::new(GAME_XIII);
        let r = in_init(&fake, |init| {
            open(
                init,
                &retail_code(),
                &FakeMemory::default(),
                &profiles::POINTS,
            )
        });
        assert!(matches!(r, Err(HubError::Unsupported { .. })), "{r:?}");
        // Verifying alone works; closing a unit that owns nothing is quiet.
        let r = in_init(&fake, |init| {
            open(init, &retail_code(), &FakeMemory::default(), &[])
        });
        assert_eq!(r, Ok(vec![]));
        // SAFETY: a complete fake context.
        let host = unsafe { Host::from_raw(fake.context()) }.unwrap();
        let unit = Unit::live(GAME_XIII).unwrap();
        close(&host, &unit);
        // An owner off the game: close removes its hook.
        static SLOTS: [AtomicUsize; 4] = [const { AtomicUsize::new(0) }; 4];
        let r = in_init(&fake, |init| {
            open_with(
                init,
                &unit,
                &retail_code(),
                &FakeMemory::default(),
                &[0x1000_1000; 4],
                &SLOTS,
                &[points::UI_WINDOW_OPEN],
            )
        });
        assert_eq!(r, Ok(vec![(points::UI_WINDOW_OPEN, Role::Install)]));
        assert_eq!(FakeHost::hooks().len(), 1);
        close(&host, &unit);
        assert!(FakeHost::hooks().is_empty());
    }
    #[cfg(all(windows, target_arch = "x86"))]
    {
        assert!(detours().iter().all(|&p| p != 0));
    }
}

pub fn records_and_errors_read_well() {
    assert_eq!(
        ServeError::Prefix.to_string(),
        "a served prefix starts with $, holds at least 6 bytes and no NUL"
    );
    assert_eq!(
        ServeError::Overlaps.to_string(),
        "the prefix overlaps one that is already served"
    );
    assert_eq!(
        ServeError::from(HubError::NotInstalled(points::UI_TEXT_ASSIGN)).to_string(),
        "ui.text_assign is not installed"
    );
    assert_eq!(TAG, "crystalworkshop-ext-sdk ui");
    assert_eq!(size_of::<PartColours>(), 0x4c);
    assert_eq!(TEAL.parts().len(), 3);
    assert_eq!(TEAL_PARTS[0].layout(), Some(Layout::Gr103));
    assert!(TEAL_PARTS[0].fits(&retail(&TEAL_PARTS[0])));
    assert!(!TEAL_PARTS[0].fits(&retail(&TEAL_PARTS[1])));
    assert_eq!(format!("{:?}", Ring::default()), "Ring");
    // Built at run time as well as in a `static`.
    let p = PartColours::new(
        Layout::GrNaviicon,
        0x20,
        0,
        name16(b"naviicon"),
        [30, 19, 14, 14],
        RIM,
        RIM,
    );
    assert_eq!((p.layout(), p.part), (Some(Layout::GrNaviicon), 0x20));
    let parts: &'static [PartColours] = Box::leak(Box::new([p]));
    assert_eq!(Skin::new(parts).parts(), [p]);
    let gui = FakeGui::new();
    gui.log(1, "a line");
    assert_eq!(gui.lines(), [(1, "a line".to_owned())]);
    let calls = FakeBanners::default();
    assert_eq!(
        calls.sublocation_title(c"$t".as_ptr().cast(), core::ptr::null(), 1, 0.0),
        Some(7)
    );
    assert_eq!(
        *calls.calls.borrow(),
        [BannerCall::SubLocation("$t".into(), String::new(), 1, 0.0)]
    );
    assert!(Painter::default().is_empty());
    assert!(format!("{:?}", WindowOpen::new(name16(b"$w"), Layout::Gr103)).contains("WindowOpen"));
}
