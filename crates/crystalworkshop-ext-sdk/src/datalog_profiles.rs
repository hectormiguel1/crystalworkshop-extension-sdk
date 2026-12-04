//! The Datalog's verified sites per game build.
//!
//! XIII Steam (`ffxiiiimg.exe`, image base `00400000`): every address and
//! byte string below was read from the retail executable on 2026-10-25
//! (`/ffxiiiimg.exe`, bounded reads and per-function disassembly).
//!
//! | Redirect | Call site | Retail target | Convention |
//! | --- | --- | --- | --- |
//! | `is_open.collect` | `00959f7e` (`AutoClip_CollectOpenClipsForCategory`) | `SaveData_IsAutoClipOpen` `0095b760` | thiscall `(save, cat, idx)`, `RET 8` |
//! | `is_open.locked` | `00b5d626` (`AutoClip_IsOpenLocked`, both `getAutoClipOpenFlag*`) | `0095b760` | as above |
//! | `open_write` | `00b5d74a` (`AutoClip_SetOpenFlagLocked`, the only open-bit write) | `SaveProgress_SetAutoClipOpenBit` `00b5e850` | thiscall `(save, cat, idx, open)`, `RET 0xc`; 1 on a new unlock |
//! | `read.detail` | `00b5d89d` (`SaveProgress_SetAutoClipReadBit`) | `SetBit32` `00b5e9f0` | thiscall `(save+0x114+cat·8, idx, value)`, `RET 8` |
//! | `read.mark_new` | `0095b24b` (`AutoClipMenu_OpenClipMarkViewed`) | `00b5e9f0` | as above |
//! | `read.mark_list` | `0095b431` (same function) | `00b5e9f0` | as above |
//! | `row.visible` | `0095ddd5` (`AutoClipCategoryMenu_Ctor`) | any bit of 64, `0095e9c0` | thiscall `(save+0xa4+cat·8)`, `RET` |
//! | `row.visible_debug` | `0095ddbb` (debug global `0282b1f8`) | `0095e9c0` | thiscall `(save+0x34+cat·8)` |
//! | `category_new.build` | `0095de26` (category list build) | `SaveProgress_AutoClipCategoryHasNew` `00b5c590` | thiscall `(save, cat)`, `RET 4` |
//! | `category_new.refresh` | `0095e21a` (`AutoClipCategoryMenu_RefreshNewBadges`) | `00b5c590` | as above |
//! | `category_new.any` | `00b5c676` (`SaveProgress_AnyAutoClipCategoryHasNew`) | `00b5c590` | as above (the 7→8 recursion at `00b5c62b` stays retail) |
//! | `pause_new` | `009e57d3` (the pause menu's Datalog row) | `SaveProgress_AnyAutoClipCategoryHasNew` `00b5c640` | thiscall `(save)`, `RET` |
//! | `entry_new` | `00959c9e` (`AutoClipMenu_SetupClipListItem`) | `AutoClipListItem_SetNewMarker` `009591d0` | thiscall `(item, show)`, `RET 4`; the caller's frame holds cat `[ebp-0x24]`, idx `[ebp-0x30]`, show `[ebp-0x1c]` |
//! | `page_key.body` | `00a1adda` (the body-text constructor `00a1ad60`) | `AutoClip_FormatBodyPageKey` `00a19a30` | cdecl `(out, 16, pair, page)` |
//! | `page_key.detail` | `00a1d1e6` (`AutoClipDetail_UpdateLoadState`, pages 1..16) | `00a19a30` | as above |
//! | `set_by_name` | `00be5fba` (`setAutoClipOpenFlagById`) | `AutoClip_SetOpenFlagByName` `00b5d770` | cdecl `(Name16*, open)` |
//! | `get_by_name` | `00be5e0c` (`getAutoClipOpenFlagById`) | `AutoClip_IsOpenByName` `00b5d650` | cdecl `(Name16*)` |
//!
//! Byte patches in the category list (`AutoClipCategoryMenu_Ctor`
//! `0095d6e0`, `AutoClipCategoryMenu_RefreshNewBadges` `0095e100`):
//!
//! | Patch | Instruction | Retail → SDK |
//! | --- | --- | --- |
//! | `rows.order` | `0095dd27 mov eax, [edx*4 + 0114b9b8]` (operand at `+3`) | `g_AutoClipCategoryOrder` → the SDK order table |
//! | `rows.count` | `0095dd1a cmp [ebp-0x30], 0x0d` | `0x0d` → `0x10` |
//! | `rows.skip` | `0095dd9d cmp [ebp-0x4c], 0x09` | `0x09` → `0xff` |
//! | `badges.bound` | `0095e207 cmp [ebp-0x18], 0x0e; jge` | `0x0e` → `0x10` |
//!
//! The last one is a finding of this work: the badge refresh skips every
//! row whose category is 14 or more (14 is handled before), so without it
//! the category 15 row would keep its first NEW badge.
//!
//! The "Datalog updated" notice is `Menu_PostUpdatedNotice(1)` `00be5f10`;
//! both script natives post it themselves when their write returned 1 and
//! `SaveProgress_IsMenuCommandUnlockedLocked(8)` `00b5d550` (the Datalog
//! command) is true. SaveProgress is the global at `0282b1f4`.
//!
//! XIII-2 and LIGHTNING RETURNS: named slots, not located yet ([`profile`]
//! answers `None`).
use crate::abi::{GAME_LR, GAME_XIII, GAME_XIII_2};
use crate::menu::profiles::{CallPatch, Pointer, SlotPatch};
use crate::sites::Site;

/// The redirected calls, in [`Profile::calls`] order.
pub mod call {
    /// `is_open.collect`.
    pub const IS_OPEN_COLLECT: usize = 0;
    /// `is_open.locked`.
    pub const IS_OPEN_LOCKED: usize = 1;
    /// `open_write`.
    pub const OPEN_WRITE: usize = 2;
    /// `read.detail`.
    pub const READ_DETAIL: usize = 3;
    /// `read.mark_new`.
    pub const READ_MARK_NEW: usize = 4;
    /// `read.mark_list`.
    pub const READ_MARK_LIST: usize = 5;
    /// `row.visible`.
    pub const ROW_VISIBLE: usize = 6;
    /// `row.visible_debug`.
    pub const ROW_VISIBLE_DEBUG: usize = 7;
    /// `category_new.build`.
    pub const CATEGORY_NEW_BUILD: usize = 8;
    /// `category_new.refresh`.
    pub const CATEGORY_NEW_REFRESH: usize = 9;
    /// `category_new.any`.
    pub const CATEGORY_NEW_ANY: usize = 10;
    /// `pause_new`.
    pub const PAUSE_NEW: usize = 11;
    /// `entry_new`.
    pub const ENTRY_NEW: usize = 12;
    /// `page_key.body`.
    pub const PAGE_KEY_BODY: usize = 13;
    /// `page_key.detail`.
    pub const PAGE_KEY_DETAIL: usize = 14;
    /// `set_by_name`.
    pub const SET_BY_NAME: usize = 15;
    /// `get_by_name`.
    pub const GET_BY_NAME: usize = 16;
    /// How many.
    pub const COUNT: usize = 17;
}

/// One byte of an instruction the SDK changes: the instruction's retail
/// bytes, the offset of the byte and the SDK's value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BytePatch {
    /// What the byte is.
    pub name: &'static str,
    /// RVA of the byte.
    pub rva: u32,
    /// Its retail value.
    pub retail: u8,
    /// The SDK's value.
    pub value: u8,
}

/// SaveProgress offsets (`[0282b1f4]`).
pub mod save {
    /// The menu-command unlock bitset (bit 8: the Datalog command).
    pub const COMMANDS: usize = 0x2c;
    /// The debug "exists" masks (`u64` per category).
    pub const EXISTS: usize = 0x34;
    /// The open masks (`u64` per category).
    pub const OPEN: usize = 0xa4;
    /// The read masks (`u64` per category).
    pub const READ: usize = 0x114;
    /// Bytes of one category's mask.
    pub const GROUP: usize = 8;
}

/// One game build's Datalog sites.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Profile {
    /// The game.
    pub game: u32,
    /// Display name for log lines.
    pub title: &'static str,
    /// Build identity, the functions the SDK calls and the code it relies
    /// on (verified before anything is written).
    pub sites: &'static [Site],
    /// Globals read through absolute loads (relocation-aware).
    pub pointers: &'static [Pointer],
    /// The redirected calls, in [`call`] order.
    pub calls: [CallPatch; call::COUNT],
    /// The category order operand (its retail value is the order table).
    pub order: SlotPatch,
    /// The byte patches.
    pub bytes: [BytePatch; 3],
    /// RVA of the SaveProgress pointer global.
    pub save_global: u32,
    /// RVA of `Menu_PostUpdatedNotice` (cdecl `(index)`).
    pub post_notice: u32,
    /// RVA of `SaveProgress_IsMenuCommandUnlockedLocked` (cdecl `(command)`).
    pub command_unlocked: u32,
    /// RVA of `AutoClip_GetRecordPairByClipName` (cdecl `(out pair, Name16*)`).
    pub record_pair: u32,
}

crate::sites! {
    const XIII_SITES = {
        "PE header offset" @ 0x3c = [0x10, 0x01, 0x00, 0x00], anchor;
        "PE TimeDateStamp" @ 0x118 = [0x57, 0x8a, 0x5c, 0x54], anchor;
        "SaveData_IsAutoClipOpen" @ 0x0055_b760 = b"\x55\x8b\xec\x51\x56\x89\x4d\xfc\x83\x7d\x0c\x40\x72\x12\x8b\x45", call;
        "SaveProgress_SetAutoClipOpenBit" @ 0x0075_e850 = b"\x55\x8b\xec\x83\xec\x08\x56\x89\x4d\xf8\xc7\x45\xfc\x00\x00\x00", call;
        "SetBit32" @ 0x0075_e9f0 = b"\x55\x8b\xec\x51\x89\x4d\xfc\x8b\x45\x08\xc1\xe8\x05\x8b\x4d\x08", call;
        "AnyBitSet64" @ 0x0055_e9c0 = b"\x55\x8b\xec\x83\xec\x08\x89\x4d\xf8\xc7\x45\xfc\x00\x00\x00\x00", call;
        "SaveProgress_AutoClipCategoryHasNew" @ 0x0075_c590 = b"\x55\x8b\xec\x83\xec\x20\x89\x4d\xe4", call;
        "SaveProgress_AnyAutoClipCategoryHasNew" @ 0x0075_c640 = b"\x55\x8b\xec\x83\xec\x0c\x89\x4d\xf4\xc7\x45\xfc\x00\x00\x00\x00", call;
        "AutoClipListItem_SetNewMarker" @ 0x0055_91d0 = b"\x55\x8b\xec\x81\xec\x90\x00\x00\x00\x89\x8d\x78\xff\xff\xff\x83", call;
        "AutoClip_FormatBodyPageKey" @ 0x0061_9a30 = b"\x55\x8b\xec\x83\xec\x10\x8b\x45\x10\x83\x78\x04\x00\x74\x14\x8b", call;
        "AutoClip_SetOpenFlagByName" @ 0x0075_d770 = b"\x55\x8b\xec\x83\xec\x1c\xc7\x45\xf4\x00\x00\x00\x00\x8b\x45\x08", call;
        "AutoClip_IsOpenByName" @ 0x0075_d650 = b"\x55\x8b\xec\x83\xec\x18\x8b\x45\x08\x50\x8d\x4d\xf0\x51\xe8\x1d", call;
        "AutoClip_GetRecordPairByClipName" @ 0x0075_d380 = b"\x55\x8b\xec\x83\xec\x40", call;
        "Menu_PostUpdatedNotice" @ 0x007e_5f10 = b"\x55\x8b\xec\x83\xec\x0c", call;
        "SaveProgress_IsMenuCommandUnlockedLocked" @ 0x0075_d550 = b"\x55\x8b\xec\x83\xec\x10\xc7\x45\xfc\x00\x00\x00\x00", call;
        "entry NEW frame (cat [ebp-0x24], idx [ebp-0x30], show [ebp-0x1c])" @ 0x0055_9c3d = b"\x89\x45\xe0\x8b\x4d\xd0\x89\x4d\xa4\x8b\x55\xdc\x89\x55\xa8\x83\x7d\xa4\x40\x72\x12\x8b\x45\xa8\x83\xc0\x01\x89\x45\xa8\x8b\x4d\xa4\x83\xe9\x40\x89\x4d\xa4\x8b\x55\xa4\xc1\xea\x05\x8b\x45\xa8\x8b\x4d\xe0\x8d\x84\xc1\x14\x01\x00\x00\x8b\x4d\xa4\x83\xe1\x1f\xbe\x01\x00\x00\x00\xd3\xe6\x23\x34\x90\xf7\xde\x1b\xf6\xf7\xde\xf7\xde\x1b\xf6\x83\xc6\x01\x89\x75\xe4\x8b\x4d\xe4\x51\x8b\x4d\x08", anchor;
        "entry NEW frame after the call" @ 0x0055_9ca3 = b"\x8b\x55\x08\x8b\x45\xdc\x89\x82\xec\x00\x00\x00\x8b\x4d\x08\x8b\x55\xd0\x89\x91\xf0\x00\x00\x00\x83\x7d\xe4\x00\x74\x34", anchor;
        "category order load opcode" @ 0x0055_dd27 = b"\x8b\x04\x95", anchor;
        "category loop bound" @ 0x0055_dd1a = b"\x83\x7d\xd0", anchor;
        "category loop bound jnc" @ 0x0055_dd1e = b"\x0f\x83", anchor;
        "category 9 skip" @ 0x0055_dd9d = b"\x83\x7d\xb4", anchor;
        "category 9 skip jnz" @ 0x0055_dda1 = b"\x75\x05", anchor;
        "badge refresh bound" @ 0x0055_e207 = b"\x83\x7d\xe8", anchor;
        "badge refresh bound jge" @ 0x0055_e20b = b"\x7d\x25", anchor;
    }
}

const fn redirect(name: &'static str, at: u32, to: u32) -> CallPatch {
    CallPatch {
        name,
        rva: at - 0x0040_0000,
        target: to - 0x0040_0000,
    }
}

/// FINAL FANTASY XIII (Steam), `ffxiiiimg.exe`.
pub const XIII_STEAM: Profile = Profile {
    game: GAME_XIII,
    title: "FINAL FANTASY XIII (Steam)",
    sites: XIII_SITES,
    pointers: &[Pointer {
        name: "AutoClipMenu_SetupClipListItem: mov eax, [SaveProgress]",
        rva: 0x0055_9c38,
        prefix: &[0xa1],
        target: 0x0242_b1f4,
    }],
    calls: [
        redirect("is_open.collect", 0x0095_9f7e, 0x0095_b760),
        redirect("is_open.locked", 0x00b5_d626, 0x0095_b760),
        redirect("open_write", 0x00b5_d74a, 0x00b5_e850),
        redirect("read.detail", 0x00b5_d89d, 0x00b5_e9f0),
        redirect("read.mark_new", 0x0095_b24b, 0x00b5_e9f0),
        redirect("read.mark_list", 0x0095_b431, 0x00b5_e9f0),
        redirect("row.visible", 0x0095_ddd5, 0x0095_e9c0),
        redirect("row.visible_debug", 0x0095_ddbb, 0x0095_e9c0),
        redirect("category_new.build", 0x0095_de26, 0x00b5_c590),
        redirect("category_new.refresh", 0x0095_e21a, 0x00b5_c590),
        redirect("category_new.any", 0x00b5_c676, 0x00b5_c590),
        redirect("pause_new", 0x009e_57d3, 0x00b5_c640),
        redirect("entry_new", 0x0095_9c9e, 0x0095_91d0),
        redirect("page_key.body", 0x00a1_adda, 0x00a1_9a30),
        redirect("page_key.detail", 0x00a1_d1e6, 0x00a1_9a30),
        redirect("set_by_name", 0x00be_5fba, 0x00b5_d770),
        redirect("get_by_name", 0x00be_5e0c, 0x00b5_d650),
    ],
    order: SlotPatch {
        name: "rows.order",
        rva: 0x0055_dd2a,
        target: 0x00d4_b9b8,
    },
    bytes: [
        BytePatch {
            name: "rows.count",
            rva: 0x0055_dd1d,
            retail: 0x0d,
            value: 0x10,
        },
        BytePatch {
            name: "rows.skip",
            rva: 0x0055_dda0,
            retail: 0x09,
            value: 0xff,
        },
        BytePatch {
            name: "badges.bound",
            rva: 0x0055_e20a,
            retail: 0x0e,
            value: 0x10,
        },
    ],
    save_global: 0x0242_b1f4,
    post_notice: 0x007e_5f10,
    command_unlocked: 0x0075_d550,
    record_pair: 0x0075_d380,
};

/// The Datalog profile of `game` (`None`: not located for that game).
pub fn profile(game: u32) -> Option<&'static Profile> {
    match game {
        GAME_XIII => Some(&XIII_STEAM),
        // Named slots: the XIII-2 and LIGHTNING RETURNS Datalogs are other
        // systems and are not located yet.
        GAME_XIII_2 | GAME_LR => None,
        _ => None,
    }
}
