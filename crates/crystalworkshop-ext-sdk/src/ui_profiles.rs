//! The UI layer's verified sites per game build.
//!
//! XIII Steam (`ffxiiiimg.exe`, image base `00400000`), every address and
//! byte string read from the retail executable on 2026-10-25 (`/ffxiiiimg.exe`,
//! bounded reads):
//!
//! | Point | Function | Convention |
//! | --- | --- | --- |
//! | `ui.window_open` | `GuiManager_CreateNamedMessageWindow` `008ef490` | thiscall `(GuiManager, Name16* name, 11 more)`, `RET 0x30`, returns the object id |
//! | `ui.mission_title` | `GuiManager_CreateMissionTitle` `008ec1a0` | thiscall `(GuiManager, textKey, ms, keepId, p4)`, `RET 0x10` |
//! | `ui.sublocation_title` | `GuiManager_CreateSubLocationTitle` `008ef800` | thiscall `(GuiManager, titleKey, subtitleKey, float time, int one)`, `RET 0x10`, returns the widget id |
//! | `ui.text_assign` | `GuiResourceString::Assign` `008fc870` | thiscall `(this, source, formatted)`, `RET 8` |
//!
//! Each entry is `push ebp; mov ebp, esp; sub esp, imm8; mov [ebp-x], ecx`
//! (6 bytes before the first instruction boundary past 5: MinHook moves
//! them). The resident layouts are `GuiManager+0x864 + 4·slot`
//! (`008e8730`): gr103 slot 2 (`+0x86c`), gr_naviicon 14 (`+0x89c`),
//! gr_sublocation 35 (`+0x8f0`), gr_mission3 37 (`+0x8f8`), gr_syswin2 40
//! (`+0x904`). A message window takes gr_syswin2 when `+0x904 != 0 &&
//! +0xa5c == 1`, else gr103 (`GuiManager_CreateMessageWindowObject`
//! `008ef3b1..008ef3f2`).
//!
//! XIII-2 and LIGHTNING RETURNS: named slots, not located yet
//! ([`profile`] answers `None`).
use crate::abi::{GAME_LR, GAME_XIII, GAME_XIII_2};
use crate::hub::{Point, points};
use crate::sites::{Site, SiteKind};

/// GuiManager `+0x864`: the resident layout table (`YkdResource*` per slot).
pub const RESIDENT: usize = 0x864;
/// GuiManager `+0xa5c`: 1 selects gr_syswin2 for message windows.
pub const SYSWIN2_SELECT: usize = 0xa5c;
/// YkdResource `+0x04`: the file data (`00a0dff6`).
pub const YKD_FILE: usize = 0x4;
/// The YKD file magic.
pub const YKD_MAGIC: [u8; 4] = *b"YKD_";
/// Part record header before the payload: `-0x10` kind, `-0x0c` id.
pub const PART_HEADER: usize = 0x10;
/// Part payload `+0x10`: the source rectangle (four dwords).
pub const PART_SRC: usize = 0x10;
/// Part payload `+0x30..+0x3c`: the corner colours (`0xAARRGGBB`), read at
/// every draw (TL, BL, TR, BR for a nine-grid: `EmitNineSliceQuads`
/// `00a6c360`).
pub const PART_CORNERS: usize = 0x30;

/// Index of `ui.window_open` in [`Profile::points`].
pub const WINDOW_OPEN: usize = 0;
/// Index of `ui.mission_title`.
pub const MISSION_TITLE: usize = 1;
/// Index of `ui.sublocation_title`.
pub const SUBLOCATION_TITLE: usize = 2;
/// Index of `ui.text_assign`.
pub const TEXT_ASSIGN: usize = 3;
/// The point IDs, in [`Profile::points`] order.
pub const POINTS: [u32; 4] = [
    points::UI_WINDOW_OPEN,
    points::UI_MISSION_TITLE,
    points::UI_SUBLOCATION_TITLE,
    points::UI_TEXT_ASSIGN,
];

/// The index of point `id` in [`Profile::points`].
pub fn index(id: u32) -> Option<usize> {
    POINTS.iter().position(|&p| p == id)
}

/// One game build's UI sites.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Profile {
    /// The game.
    pub game: u32,
    /// The four points, in [`POINTS`] order.
    pub points: [Point; 4],
    /// The sites the layer calls or relies on (verified by `ui::open`).
    pub sites: &'static [Site],
    /// RVA of `g_pGuiManager`.
    pub gui_manager: u32,
    /// RVA of `FindPartPayloadByResourceId` (cdecl `(file, id)` → payload).
    pub find_part: u32,
    /// RVA of `Gui_ShowMissionTitle` (cdecl `(textKey, ms)`).
    pub show_mission_title: u32,
    /// RVA of `Gui_ShowSubLocationTitle` (cdecl `(title, subtitle, one, float time)`).
    pub show_sublocation_title: u32,
}

crate::sites! {
    /// XIII Steam: the functions the layer calls and the code it relies on.
    pub const XIII_SITES = {
        "FindPartPayloadByResourceId (00a0f790)"
            @ 0x0060_f790
            = b"\x55\x8b\xec\x83\xec\x2c\x8b\x45\x08\x83\xc0\x10\x89\x45\x08\x8b",
            call;
        // push 0; push 1; push ms; push key; mov ecx,[g_pGuiManager];
        // call GuiManager_CreateMissionTitle; pop ebp; ret
        "Gui_ShowMissionTitle (008df680)"
            @ 0x004d_f680
            = b"\x55\x8b\xec\x6a\x00\x6a\x01\x8b\x45\x0c\x50\x8b\x4d\x08\x51\x8b\x0d\x4c\x6a\x82\x02\xe8\x06\xcb\x00\x00\x5d\xc3",
            call;
        "Gui_ShowSubLocationTitle (008db1a0)"
            @ 0x004d_b1a0
            = b"\x55\x8b\xec\x51\x8b\x0d\x4c\x6a\x82\x02\xe8\xe1\xd4\x00\x00\x8b",
            call;
        // cmp [ecx+0x904],0; jz; cmp [edx+0xa5c],1; jnz; mov ecx,[eax+0x904]
        "CreateMessageWindowObject: gr_syswin2 when +0x904 && +0xa5c == 1"
            @ 0x004e_f3b1
            = b"\x8b\x4d\xc8\x83\xb9\x04\x09\x00\x00\x00\x74\x23\x8b\x55\xc8\x83\xba\x5c\x0a\x00\x00\x01\x75\x17\x8b\x45\xc8\x8b\x88\x04\x09\x00\x00\x89",
            anchor;
        "CreateMessageWindowObject: mov edx,[ecx+0x86c] (gr103)"
            @ 0x004e_f3e3
            = b"\x8b\x91\x6c\x08\x00\x00",
            anchor;
        "GuiManager_CreateMissionTitle: mov eax,[edx+0x8f8] (gr_mission3)"
            @ 0x004e_c1f4
            = b"\x8b\x82\xf8\x08\x00\x00",
            anchor;
        "GuiSubLocationTitle_Construct: slot 0x23 of +0x864 (gr_sublocation)"
            @ 0x0061_8e19
            = b"\xb8\x23\x00\x00\x00\xc1\xe0\x02\x8b\x4d\xc8\x8b\x94\x01\x64\x08\x00\x00",
            anchor;
        "GuiManager_ConstructNaviMap: mov edx,[ecx+0x89c] (gr_naviicon)"
            @ 0x004f_4ece
            = b"\x8b\x91\x9c\x08\x00\x00",
            anchor;
        "InstantiateComponentTree: cmp [eax+4],0 (YkdResource file)"
            @ 0x0060_dff6
            = b"\x83\x78\x04\x00\x75\x07\x33\xc0",
            anchor;
    }
}

/// The XIII Steam profile.
pub const XIII: Profile = Profile {
    game: GAME_XIII,
    points: [
        Point {
            id: points::UI_WINDOW_OPEN,
            site: Site {
                name: "GuiManager_CreateNamedMessageWindow",
                rva: 0x004e_f490,
                bytes: b"\x55\x8b\xec\x83\xec\x68\x89\x4d\xbc\x8b\x4d\xbc\xe8\xef\x91\xff",
                kind: SiteKind::Hook,
            },
        },
        Point {
            id: points::UI_MISSION_TITLE,
            site: Site {
                name: "GuiManager_CreateMissionTitle",
                rva: 0x004e_c1a0,
                bytes: b"\x55\x8b\xec\x83\xec\x18\x89\x4d\xec\x8b\x4d\xec\xe8\xdf\xc4\xff",
                kind: SiteKind::Hook,
            },
        },
        Point {
            id: points::UI_SUBLOCATION_TITLE,
            site: Site {
                name: "GuiManager_CreateSubLocationTitle",
                rva: 0x004e_f800,
                bytes: b"\x55\x8b\xec\x83\xec\x14\x89\x4d\xf0\x8b\x4d\xf0\xe8\x7f\x8e\xff",
                kind: SiteKind::Hook,
            },
        },
        Point {
            id: points::UI_TEXT_ASSIGN,
            site: Site {
                name: "GuiResourceString::Assign",
                rva: 0x004f_c870,
                bytes: b"\x55\x8b\xec\x83\xec\x44\x89\x4d\xbc\x8b\x45\xbc\x0f\xb7\x48\x0c",
                kind: SiteKind::Hook,
            },
        },
    ],
    sites: XIII_SITES,
    gui_manager: 0x0242_6a4c,
    find_part: 0x0060_f790,
    show_mission_title: 0x004d_f680,
    show_sublocation_title: 0x004d_b1a0,
};

/// The UI profile of `game` (`None`: not located for that game).
pub fn profile(game: u32) -> Option<&'static Profile> {
    match game {
        GAME_XIII => Some(&XIII),
        // Named slots: the XIII-2 and LIGHTNING RETURNS GUI functions are
        // not located yet.
        GAME_XIII_2 | GAME_LR => None,
        _ => None,
    }
}
