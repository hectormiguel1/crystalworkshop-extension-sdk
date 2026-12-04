//! The live game (i686 Windows): the menu's detours, the game functions
//! they call and the shared sections.
use super::profiles::{HelpAbi, MessageAbi, Profile};
use super::registry::{self, Registry, RegistryError};
use super::{GameOps, Owner, Platform};
use crate::image::Image;
use crate::sites::Memory;
use crate::win::{self, LiveMemory};
use core::sync::atomic::{AtomicPtr, Ordering};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::OnceLock;

/// The patch owner's state per game (XIII, XIII-2, LR), set before the
/// first patch is written.
static OWNERS: [OnceLock<Owner>; 3] = [const { OnceLock::new() }; 3];
/// This unit's view of each game's shared section.
static VIEWS: [AtomicPtr<Registry>; 3] = [const { AtomicPtr::new(core::ptr::null_mut()) }; 3];

fn index(game: u32) -> Option<usize> {
    (1..=3).contains(&game).then(|| game as usize - 1)
}

fn owner(game: usize) -> Option<&'static Owner> {
    OWNERS.get(game.wrapping_sub(1))?.get()
}

/// Map (once) the named shared section of `T` for `game`.
fn view<T>(
    views: &[AtomicPtr<T>; 3],
    game: u32,
    name: fn(u32, u32) -> Vec<u16>,
) -> Result<&'static T, RegistryError> {
    let view = &views[index(game).ok_or(RegistryError::Game(game))?];
    let mut at = view.load(Ordering::Acquire);
    if at.is_null() {
        let name = name(game, win::process_id());
        let (mapping, fresh) =
            win::map_shared_handle(&name, size_of::<T>()).ok_or(RegistryError::Section)?;
        // A racing first call's duplicate view and handle are released.
        at = crate::hub::publish_once(view, fresh as *mut T, |lost| {
            win::release_shared(mapping, lost as usize)
        });
    }
    // SAFETY: the mapped section (zero-filled when new, which is an empty
    // table) stays mapped for the process.
    Ok(unsafe { &*at })
}

/// Calls into the game at `base + rva`.
struct LiveOps {
    profile: &'static Profile,
    base: usize,
}

impl LiveOps {
    fn at(&self, rva: u32) -> usize {
        self.base + rva as usize
    }
}

impl GameOps for LiveOps {
    fn read_u32(&self, at: usize) -> Option<u32> {
        LiveMemory.read_u32(at)
    }

    fn add_item(&self, list: usize, text: *const u8, id: u32) {
        // SAFETY: a verified `thiscall AddItem(list, text, id)`.
        unsafe {
            let add: unsafe extern "thiscall" fn(usize, *const u8, u32) =
                core::mem::transmute(self.at(self.profile.add_item));
            add(list, text, id);
        }
    }

    fn set_help(&self, text: *const u8) {
        let Some(manager) = self.read_u32(self.at(self.profile.help_manager)) else {
            return;
        };
        if manager == 0 {
            return;
        }
        let set = self.at(self.profile.set_help);
        // SAFETY: the verified help setter with its verified arguments.
        unsafe {
            match self.profile.help_abi {
                HelpAbi::Text => {
                    let f: unsafe extern "thiscall" fn(usize, *const u8) =
                        core::mem::transmute(set);
                    f(manager as usize, text);
                }
                HelpAbi::TextAndFlags => {
                    let f: unsafe extern "thiscall" fn(usize, *const u8, u32, u32) =
                        core::mem::transmute(set);
                    f(manager as usize, text, 0, 0);
                }
            }
        }
    }
}

fn show(profile: &'static Profile, base: usize, menu: usize, text: *const u8) {
    let ops = LiveOps { profile, base };
    let at = ops.at(profile.message);
    // SAFETY: the verified notice function with its verified arguments; a
    // created window is opened through its own vtable.
    unsafe {
        match profile.message_abi {
            MessageAbi::Menu => {
                let f: unsafe extern "thiscall" fn(usize, *const u8) = core::mem::transmute(at);
                f(menu, text);
            }
            MessageAbi::Text => {
                let f: unsafe extern "C" fn(*const u8) = core::mem::transmute(at);
                f(text);
            }
            MessageAbi::CreateThenOpen { open } => {
                let create: unsafe extern "C" fn(*const u8) -> usize = core::mem::transmute(at);
                let window = create(text);
                let method = ops
                    .read_u32(window)
                    .and_then(|vtable| ops.read_u32(vtable as usize + open as usize));
                if let (true, Some(method)) = (window != 0, method) {
                    let f: unsafe extern "thiscall" fn(usize, u32, u32) =
                        core::mem::transmute(method as usize);
                    f(window, 0, 1);
                }
            }
        }
    }
}

/// The append hook: mod rows, then the original `SetCursor(list, index)`.
unsafe extern "thiscall" fn append_hook<const G: usize>(list: usize, index: i32) {
    let Some(owner) = owner(G) else {
        return;
    };
    let ops = LiveOps {
        profile: owner.profile,
        base: owner.base,
    };
    let _ = catch_unwind(AssertUnwindSafe(|| super::append_rows(owner, &ops, list)));
    // SAFETY: the verified retail target of the patched call.
    unsafe {
        let original: unsafe extern "thiscall" fn(usize, i32) =
            core::mem::transmute(ops.at(owner.profile.append.target));
        original(list, index);
    }
}

/// The decide hook: mod IDs are answered here; the rest reach the original.
unsafe extern "thiscall" fn decide_hook<const G: usize>(menu: usize) {
    let Some(owner) = owner(G) else {
        return;
    };
    let ops = LiveOps {
        profile: owner.profile,
        base: owner.base,
    };
    // A panic leaves the command unopened: nothing reaches the save write.
    if !catch_unwind(AssertUnwindSafe(|| super::decide(owner, &ops, menu))).unwrap_or(true) {
        // SAFETY: the verified retail target of the patched call.
        unsafe {
            let original: unsafe extern "thiscall" fn(usize) =
                core::mem::transmute(ops.at(owner.profile.decide.target));
            original(menu);
        }
    }
}

/// The help hook: mod IDs get their text; the rest reach the original.
unsafe extern "thiscall" fn help_hook<const G: usize>(menu: usize) {
    let Some(owner) = owner(G) else {
        return;
    };
    let ops = LiveOps {
        profile: owner.profile,
        base: owner.base,
    };
    if !catch_unwind(AssertUnwindSafe(|| super::help(owner, &ops, menu))).unwrap_or(false) {
        // SAFETY: the verified retail value of the replaced slot.
        unsafe {
            let original: unsafe extern "thiscall" fn(usize) =
                core::mem::transmute(ops.at(owner.profile.help.target));
            original(menu);
        }
    }
}

type AppendFn = unsafe extern "thiscall" fn(usize, i32);
type MenuFn = unsafe extern "thiscall" fn(usize);

fn detours_of<const G: usize>() -> [usize; 3] {
    [
        append_hook::<G> as AppendFn as usize,
        decide_hook::<G> as MenuFn as usize,
        help_hook::<G> as MenuFn as usize,
    ]
}

/// The running game.
pub(crate) struct Live;

impl Platform for Live {
    fn read(&self, image: Image, rva: u32, out: &mut [u8]) -> bool {
        // SAFETY: `Image::read` bounds-checks and refuses an unmapped range.
        unsafe { image.read(rva, out) }
    }

    fn write(&self, image: Image, rva: u32, bytes: &[u8]) -> bool {
        // SAFETY: verified patch sites (a call operand or a vtable slot).
        unsafe { image.write(rva, bytes) }
    }

    fn memory(&self) -> &dyn Memory {
        &LiveMemory
    }

    fn registry(&self, game: u32) -> Result<&'static Registry, RegistryError> {
        view(&VIEWS, game, registry::section_name)
    }

    fn module(&self) -> usize {
        win::module_base(super::dispatch as super::DispatchFn as usize)
    }

    fn detours(&self, game: u32) -> [usize; 3] {
        match game {
            1 => detours_of::<1>(),
            2 => detours_of::<2>(),
            3 => detours_of::<3>(),
            _ => [0; 3],
        }
    }

    fn pin(&self) -> bool {
        win::pin_module(super::dispatch as super::DispatchFn as usize)
    }

    fn adopt(&self, owner: Owner) {
        if let Some(i) = index(owner.profile.game) {
            let _ = OWNERS[i].set(owner);
        }
    }

    fn show_message(&self, profile: &'static Profile, base: usize, menu: usize, text: *const u8) {
        show(profile, base, menu, text);
    }
}

#[cfg(test)]
#[path = "menu_native_tests.rs"]
mod tests;
