//! The verified main-menu builds: one [`Profile`] per game (Steam).
//!
//! Every address is an RVA in the main image and every byte was read from
//! the verified executable. A profile proves its build three ways, and the
//! menu refuses to touch anything unless all of them hold:
//!
//! * [`Profile::sites`]: the PE header's `e_lfanew` and `TimeDateStamp`
//!   (the build identity), and the entry of every game function the menu
//!   calls, with their retail bytes;
//! * [`Profile::pointers`]: instructions that load a game global, checked
//!   against the image base the loader chose (relocation-aware);
//! * the three patch sites ([`Profile::append`], [`Profile::decide`],
//!   [`Profile::help`]), whose retail bytes are derived from their targets.
//!
//! Microsoft Store builds are not profiled: their identity differs, so the
//! check fails closed and the menu reports an unknown build.
use crate::abi;
use crate::sites::Site;

/// Rows a main-menu list holds (its widget, label, badge, ID and flag
/// arrays are 16 long; the game's add function does not check).
pub const ROWS: usize = 16;

/// The store build a profile describes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edition {
    /// The Steam release.
    Steam,
}

impl Edition {
    /// `"Steam"`.
    pub const fn text(self) -> &'static str {
        match self {
            Edition::Steam => "Steam",
        }
    }
}

/// An instruction that loads a game global by absolute address: `prefix`
/// (the opcode bytes) followed by the little-endian address of `target`,
/// so the check follows the image base the loader chose.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pointer {
    /// What the instruction is.
    pub name: &'static str,
    /// RVA of the instruction.
    pub rva: u32,
    /// Its opcode bytes before the address.
    pub prefix: &'static [u8],
    /// RVA of the global it addresses.
    pub target: u32,
}

/// A 5-byte `call rel32` the menu redirects: its retail bytes call `target`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CallPatch {
    /// What the call is.
    pub name: &'static str,
    /// RVA of the `call` instruction.
    pub rva: u32,
    /// RVA of the function it calls in the retail build.
    pub target: u32,
}

impl CallPatch {
    /// The retail bytes: `e8` and `target` relative to the next instruction.
    pub const fn retail(&self) -> [u8; 5] {
        call_bytes(self.rva, self.target)
    }
}

/// `e8 rel32` at `at` calling `to` (both RVAs or both absolute addresses).
pub const fn call_bytes(at: u32, to: u32) -> [u8; 5] {
    let rel = to.wrapping_sub(at.wrapping_add(5)).to_le_bytes();
    [0xe8, rel[0], rel[1], rel[2], rel[3]]
}

/// A 4-byte function pointer (a vtable slot) the menu replaces: its retail
/// value is the address of `target`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SlotPatch {
    /// What the slot is.
    pub name: &'static str,
    /// RVA of the slot.
    pub rva: u32,
    /// RVA of the function it holds in the retail build.
    pub target: u32,
}

/// How the game's help-line setter is called (`thiscall` on the GUI
/// manager the profile's [`Profile::help_manager`] global points to).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HelpAbi {
    /// `set(manager, text)`.
    Text,
    /// `set(manager, text, 0, 0)`.
    TextAndFlags,
}

/// How the game's notice window is opened with a text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MessageAbi {
    /// `thiscall show(menu, text)`: builds and opens the window.
    Menu,
    /// `cdecl create(text) -> window`, then `thiscall window->vtable[slot](0, 1)` opens it.
    CreateThenOpen {
        /// Byte offset of the open method in the window's vtable.
        open: u32,
    },
    /// `cdecl show(text)`: builds and opens the window.
    Text,
}

/// Field offsets of the menu object and its list widget.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout {
    /// List: command IDs (`u32[16]`).
    pub ids: u32,
    /// List: row flags (`u32[16]`; bit 0 "new", bit 1 disabled).
    pub flags: u32,
    /// List: row count.
    pub count: u32,
    /// List: cursor row (`-1` = none).
    pub cursor: u32,
    /// Menu: the command list the rows are added to.
    pub command_list: u32,
    /// Menu: the list that has the cursor (what decide reads).
    pub active_list: u32,
    /// Menu: the sub-option list; while it is the active list the help line
    /// is the game's.
    pub option_list: Option<u32>,
    /// Menu: a byte that must equal the value for decide to act (the game
    /// checks it inside the decide call the menu replaces).
    pub decide_gate: Option<(u32, u8)>,
    /// Menu: `(object, field)`: while the `u32` at `[menu + object] + field`
    /// is not `-1` (a character is being picked) the help line is the game's.
    pub help_substate: Option<(u32, u32)>,
}

/// One verified build of one game's main (pause) menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Profile {
    /// [`abi::GAME_XIII`], [`abi::GAME_XIII_2`] or [`abi::GAME_LR`].
    pub game: u32,
    /// The store build.
    pub edition: Edition,
    /// Display name for log lines.
    pub title: &'static str,
    /// Build identity and every function the menu calls (retail bytes;
    /// the function entries are `call` sites).
    pub sites: &'static [Site],
    /// Globals the menu reads, through the instructions that load them.
    pub pointers: &'static [Pointer],
    /// The call after the game adds its rows (`SetCursor(list, 0)`); the
    /// menu adds its rows first.
    pub append: CallPatch,
    /// The call that opens the selected command (it first marks the command
    /// as seen in the save's progress data); mod IDs never reach it.
    pub decide: CallPatch,
    /// The menu's help-line method; mod IDs get their own help text.
    pub help: SlotPatch,
    /// `thiscall AddItem(list, text, id)`.
    pub add_item: u32,
    /// The help-line setter (see [`HelpAbi`]).
    pub set_help: u32,
    /// The global holding the GUI manager the help setter is called on.
    pub help_manager: u32,
    /// The help setter's arguments.
    pub help_abi: HelpAbi,
    /// Whether the help line caches its text by prefix, so a changed custom
    /// text must be cleared with an empty one first.
    pub help_clear_first: bool,
    /// The notice window (see [`MessageAbi`]).
    pub message: u32,
    /// How the notice window is opened.
    pub message_abi: MessageAbi,
    /// Field offsets.
    pub layout: Layout,
    /// The most rows the game adds itself.
    pub retail_rows: usize,
}

impl Profile {
    /// How many mod entries fit: [`ROWS`] minus the game's own rows.
    pub const fn entries(&self) -> usize {
        ROWS - self.retail_rows
    }
}

crate::sites! {
    const XIII_SITES = {
        "PE header offset" @ 0x3c = [0x10, 0x01, 0x00, 0x00], anchor;
        "PE TimeDateStamp" @ 0x118 = [0x57, 0x8a, 0x5c, 0x54], anchor;
        "GuiMainMenuList_SetCursor" @ 0x0065_2fd0 = b"\x55\x8b\xec\x51\x89\x4d\xfc\x8b\x45\xfc\x83\xb8\x00\x06\x00\x00", call;
        "GuiMainMenuList_AddItem" @ 0x0065_3100 = b"\x55\x8b\xec\x81\xec\x58\x01\x00\x00\x89\x8d\xbc\xfe\xff\xff", call;
        "GuiPauseMenu_OpenSelectedCommand" @ 0x005e_69c0 = b"\x55\x8b\xec\x81\xec\x00\x02\x00\x00\x89\x8d\x3c\xfe\xff\xff", call;
        "GuiPauseMenu_UpdateHelp" @ 0x005e_80b0 = b"\x55\x8b\xec\x83\xec\x7c", call;
        "GuiManager_SetHelpText" @ 0x004f_61d0 = b"\x55\x8b\xec\x83\xec\x14\x89\x4d\xec\x8b\x4d\xec", call;
        "GuiPauseMenu_ShowMessage" @ 0x005e_8670 = b"\x55\x8b\xec\x83\xec\x18\x89\x4d\xec\x68\x30\x03\x00\x00", call;
    }
}

crate::sites! {
    const XIII_2_SITES = {
        "PE header offset" @ 0x3c = [0x10, 0x01, 0x00, 0x00], anchor;
        "PE TimeDateStamp" @ 0x118 = [0xbe, 0x43, 0x80, 0x54], anchor;
        "GuiMainMenuList_SetCursor" @ 0x004d_5560 = b"\x83\xb9\x00\x06\x00\x00\x02\x8b\x44\x24\x04\x75\x0e\x83\xf8\xff", call;
        "GuiMainMenuList_AddItem" @ 0x004d_5590 = b"\x83\xec\x24\x53\x55\x56\x57\x33\xd2\x8b\xf9\x39\x97\x00\x06\x00", call;
        "GuiMainTopMenu_OpenSelectedCommand" @ 0x0047_cf40 = b"\x56\x8b\xf1\x8b\x86\x8c\x00\x00\x00\x83\xb8\x20\x02\x00\x00\x00", call;
        "GuiMainTopMenu_UpdateHelp" @ 0x0047_a5e0 = b"\x8b\x41\x7c\x83\xb8\x64\x01\x00\x00\xff\x74\x15", call;
        "GuiManager_SetHelpText" @ 0x0038_a210 = b"\x53\x56\x8b\xf1\x8d\x5e\x08\x6a\x00\x8b\xcb\xe8\x40\x93\xef\xff", call;
        "GuiMessageWindow_CreateNotice" @ 0x003a_5580 = b"\xd9\xee\x8b\x44\x24\x04\x56", call;
    }
}

crate::sites! {
    const LR_SITES = {
        "PE header offset" @ 0x3c = [0x40, 0x01, 0x00, 0x00], anchor;
        "PE TimeDateStamp" @ 0x148 = [0xc4, 0xa2, 0xd2, 0x60], anchor;
        "GuiMainMenuList_SetCursor" @ 0x0049_4380 = b"\x55\x8b\xec\x83\xb9\xe4\x05\x00\x00\x02\x8b\x45\x08\x75\x0f\x83", call;
        "GuiMainMenuList_AddItem" @ 0x0049_43b0 = b"\x55\x8b\xec\x6a\xff\x68", call;
        "GuiMainMenuList_AddItem body" @ 0x0049_43ba = b"\x64\xa1\x00\x00\x00\x00\x50\x83\xec\x28\x53\x56\x57", anchor;
        "GuiMainTopMenu_OnDecide" @ 0x0043_0770 = b"\x80\x79\x40\x05\x75\x05\xe9\xb5\xf6\xff\xff\xc3", call;
        "GuiMainTopMenu_UpdateHelp" @ 0x0042_f430 = b"\x8b\x81\x8c\x00\x00\x00\x8b\x88\x08\x02\x00\x00\x83\xf9\xff", call;
        "GuiSystem_SetHelpText" @ 0x003a_41b0 = b"\x55\x8b\xec\x56\x8b\xf1\xe8\xd5\xe4\xff\xff\x8b\x8e\xb4\x0a\x00", call;
        "GuiMainTopMenu_ShowMessage" @ 0x0042_f150 = b"\x55\x8b\xec\x8b\x45\x08\x6a\x00\x6a\x00\x6a\x00\x50\xe8\x5e\x22", call;
    }
}

/// `mov ecx, dword ptr [abs32]`.
const MOV_ECX_ABS: &[u8] = &[0x8b, 0x0d];

/// FINAL FANTASY XIII (Steam): the Items/Configuration main menu (`ffxiiiimg.exe`).
pub const XIII_STEAM: Profile = Profile {
    game: abi::GAME_XIII,
    edition: Edition::Steam,
    title: "FINAL FANTASY XIII (Steam)",
    sites: XIII_SITES,
    pointers: &[Pointer {
        name: "GuiPauseMenu_ShowMessage: mov ecx, [GuiManager]",
        rva: 0x005e_86a9,
        prefix: MOV_ECX_ABS,
        target: 0x0242_6a4c,
    }],
    append: CallPatch {
        name: "GuiPauseMenu_Construct: call SetCursor",
        rva: 0x005e_59cb,
        target: 0x0065_2fd0,
    },
    decide: CallPatch {
        name: "GuiPauseMenu_OnDecide: call OpenSelectedCommand",
        rva: 0x005e_6958,
        target: 0x005e_69c0,
    },
    help: SlotPatch {
        name: "GuiPauseMenu vtable: UpdateHelp",
        rva: 0x00d5_4ae8,
        target: 0x005e_80b0,
    },
    add_item: 0x0065_3100,
    set_help: 0x004f_61d0,
    help_manager: 0x0242_6a4c,
    help_abi: HelpAbi::Text,
    help_clear_first: true,
    message: 0x005e_8670,
    message_abi: MessageAbi::Menu,
    layout: Layout {
        ids: 0x1a0,
        flags: 0x1e0,
        count: 0x220,
        cursor: 0x224,
        command_list: 0x80,
        active_list: 0x88,
        option_list: Some(0x84),
        decide_gate: None,
        help_substate: None,
    },
    retail_rows: 10,
};

/// FINAL FANTASY XIII-2 (Steam): the main menu (`ffxiii2img.exe`).
pub const XIII_2_STEAM: Profile = Profile {
    game: abi::GAME_XIII_2,
    edition: Edition::Steam,
    title: "FINAL FANTASY XIII-2 (Steam)",
    sites: XIII_2_SITES,
    pointers: &[Pointer {
        name: "GuiMainTopMenu_UpdateHelp: mov ecx, [GuiSystem]",
        rva: 0x0047_a69c,
        prefix: MOV_ECX_ABS,
        target: 0x04d4_de0c,
    }],
    append: CallPatch {
        name: "GuiMainTopMenu_Construct: call SetCursor",
        rva: 0x0047_dd21,
        target: 0x004d_5560,
    },
    decide: CallPatch {
        name: "GuiMainTopMenu_InputCallback: call OpenSelectedCommand",
        rva: 0x0047_e374,
        target: 0x0047_cf40,
    },
    help: SlotPatch {
        name: "GuiMainTopMenu vtable: UpdateHelp",
        rva: 0x009f_d68c,
        target: 0x0047_a5e0,
    },
    add_item: 0x004d_5590,
    set_help: 0x0038_a210,
    help_manager: 0x04d4_de0c,
    help_abi: HelpAbi::TextAndFlags,
    help_clear_first: false,
    message: 0x003a_5580,
    message_abi: MessageAbi::CreateThenOpen { open: 0x17c },
    layout: Layout {
        ids: 0x1a0,
        flags: 0x1e0,
        count: 0x220,
        cursor: 0x224,
        command_list: 0x84,
        active_list: 0x8c,
        option_list: Some(0x88),
        decide_gate: None,
        help_substate: Some((0x7c, 0x164)),
    },
    retail_rows: 14,
};

/// LIGHTNING RETURNS: FINAL FANTASY XIII (Steam): the main menu (`LRFF13.exe`).
pub const LR_STEAM: Profile = Profile {
    game: abi::GAME_LR,
    edition: Edition::Steam,
    title: "LIGHTNING RETURNS (Steam)",
    sites: LR_SITES,
    pointers: &[Pointer {
        name: "GuiMainTopMenu_UpdateHelp: mov ecx, [GuiSystem]",
        rva: 0x0042_f470,
        prefix: MOV_ECX_ABS,
        target: 0x04cf_19f4,
    }],
    append: CallPatch {
        name: "GuiMainTopMenu_Construct: call SetCursor",
        rva: 0x0043_0cd9,
        target: 0x0049_4380,
    },
    decide: CallPatch {
        name: "GuiMainTopMenu_HidListener_OnInput: call OnDecide",
        rva: 0x0043_07bd,
        target: 0x0043_0770,
    },
    help: SlotPatch {
        name: "GuiMainTopMenu vtable: UpdateHelp",
        rva: 0x01cc_e548,
        target: 0x0042_f430,
    },
    add_item: 0x0049_43b0,
    set_help: 0x003a_41b0,
    help_manager: 0x04cf_19f4,
    help_abi: HelpAbi::TextAndFlags,
    // GuiSystem_SetHelpText ends in a setter that skips a text whose first
    // 15 bytes equal the cached ones (007f3d60).
    help_clear_first: true,
    message: 0x0042_f150,
    message_abi: MessageAbi::Text,
    layout: Layout {
        ids: 0x184,
        flags: 0x1c4,
        count: 0x204,
        cursor: 0x208,
        command_list: 0x8c,
        active_list: 0x90,
        option_list: None,
        decide_gate: Some((0x40, 5)),
        help_substate: None,
    },
    retail_rows: 10,
};

/// Every profiled build.
pub const PROFILES: [&Profile; 3] = [&XIII_STEAM, &XIII_2_STEAM, &LR_STEAM];

/// The profile for `game`, or `None` for a game without one.
pub fn for_game(game: u32) -> Option<&'static Profile> {
    PROFILES.into_iter().find(|p| p.game == game)
}
