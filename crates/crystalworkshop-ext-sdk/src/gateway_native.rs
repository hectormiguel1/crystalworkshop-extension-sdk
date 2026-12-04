//! The owner's detour on `Party_CallNative` (i686 Windows): a channel's
//! handler answers, everything else runs the original through the
//! owner's trampoline.
use super::{Call, answer, valid_channel};
use crate::abi::GAME_XIII;
use crate::hub::{Unit, native::mapped, points};

type Original = unsafe extern "C" fn(u32, u32, u32, u32, u32, usize) -> u32;

fn unpinned() -> bool {
    false
}

/// `Party_CallNative(op, version, query, a, b, string)`, cdecl.
unsafe extern "C" fn detour_xiii(
    op: u32,
    version: u32,
    query: u32,
    a: u32,
    b: u32,
    string: usize,
) -> u32 {
    // The owner mapped the section before it hooked.
    let Some(table) = mapped(GAME_XIII) else {
        return 0;
    };
    let unit = Unit::new(table, 0, GAME_XIII, unpinned);
    if valid_channel(op)
        && let Some(value) = answer(&unit, &Call::new(op, version, query, a, b, string))
    {
        return value as u32;
    }
    match unit.trampoline(points::GATEWAY) {
        0 => 0,
        // SAFETY: the owner's MinHook trampoline of the verified entry.
        original => unsafe {
            core::mem::transmute::<usize, Original>(original)(op, version, query, a, b, string)
        },
    }
}

/// The detour's address.
pub(super) fn detour() -> usize {
    detour_xiii as Original as usize
}
