//! The live process (i686 Windows): the hub section of each game, mapped
//! once, and this unit's module identity and pin.
use super::{Hub, HubError, LAYOUT, Unit};
use crate::shared::{SectionError, section_name};
use crate::win;
use core::sync::atomic::{AtomicPtr, Ordering};

/// This unit's view of each game's section (XIII, XIII-2, LR).
static VIEWS: [AtomicPtr<Hub>; 3] = [const { AtomicPtr::new(core::ptr::null_mut()) }; 3];

/// Map (once) the hub section of `game`.
pub(crate) fn view(game: u32) -> Result<&'static Hub, HubError> {
    let index = (1..=3)
        .contains(&game)
        .then(|| game as usize - 1)
        .ok_or(HubError::Section(SectionError::Game(game)))?;
    let slot = &VIEWS[index];
    let mut at = slot.load(Ordering::Acquire);
    if at.is_null() {
        let name = section_name("hub", LAYOUT, game, win::process_id());
        let (mapping, view) = win::map_shared_handle(&name, size_of::<Hub>())
            .ok_or(HubError::Section(SectionError::Section))?;
        // Two racing first calls each map the (same, named) section: the
        // loser's view and handle are released, the winner's stays.
        at = super::publish_once(slot, view as *mut Hub, |lost| {
            win::release_shared(mapping, lost as usize)
        });
    }
    // SAFETY: the mapped section (zero-filled when new: an empty table)
    // stays mapped for the process.
    Ok(unsafe { &*at })
}

/// The view already mapped for `game` (detour paths never map).
pub(crate) fn mapped(game: u32) -> Option<&'static Hub> {
    let at = VIEWS
        .get((game as usize).wrapping_sub(1))?
        .load(Ordering::Acquire);
    // SAFETY: as in `view`.
    (!at.is_null()).then(|| unsafe { &*at })
}

fn pin() -> bool {
    win::pin_module(pin as fn() -> bool as usize)
}

/// This unit in the running process.
pub(crate) fn live(game: u32) -> Result<Unit, HubError> {
    let module = win::module_base(pin as fn() -> bool as usize);
    Ok(Unit::new(view(game)?, module, game, pin))
}
