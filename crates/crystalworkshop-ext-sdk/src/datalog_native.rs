//! The live game (i686 Windows): the owner's redirects, the game functions
//! they call and the shared section.
//!
//! Every redirect has the retail convention of the call it replaces and
//! answers from the owner's view of the section ([`super::registry`]); for
//! anything that is not a registered entry it calls the retail target with
//! the caller's own arguments. A panic gives the retail answer.
use super::profiles::{call, save};
use super::registry::{self, Answer, LAYOUT, PageKey, Section};
use super::{Owner, Process};
use crate::image::Image;
use crate::shared::{SectionError, section_name};
use crate::sites::Memory;
use crate::win::{self, LiveMemory};
use core::sync::atomic::{AtomicPtr, AtomicUsize, Ordering};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::OnceLock;

/// The owner's state (set before the first patch is written).
static OWNER: OnceLock<Owner> = OnceLock::new();
/// `AutoClipListItem_SetNewMarker`, for the naked entry-NEW bridge.
static SET_NEW_MARKER: AtomicUsize = AtomicUsize::new(0);
/// This unit's view of each game's section (XIII, XIII-2, LR).
static VIEWS: [AtomicPtr<Section>; 3] = [const { AtomicPtr::new(core::ptr::null_mut()) }; 3];

fn owner() -> Option<&'static Owner> {
    OWNER.get()
}

fn guarded<R>(f: impl FnOnce() -> R) -> Option<R> {
    catch_unwind(AssertUnwindSafe(f)).ok()
}

fn target(o: &Owner, i: usize) -> usize {
    o.base + o.profile.calls[i].target as usize
}

fn save_progress(o: &Owner) -> usize {
    LiveMemory
        .read_u32(o.base + o.profile.save_global as usize)
        .unwrap_or(0) as usize
}

type IsOpenFn = unsafe extern "thiscall" fn(usize, u32, u32) -> u32;
type OpenWriteFn = unsafe extern "thiscall" fn(usize, u32, u32, u32) -> u32;
type SetBitFn = unsafe extern "thiscall" fn(usize, u32, u32);
type AnyBitFn = unsafe extern "thiscall" fn(usize) -> u32;
type HasNewFn = unsafe extern "thiscall" fn(usize, u32) -> u32;
type PageKeyFn = unsafe extern "C" fn(*mut u8, u32, usize, u32) -> *mut u8;
type SetByNameFn = unsafe extern "C" fn(*const [u8; 16], u32) -> u32;
type GetByNameFn = unsafe extern "C" fn(*const [u8; 16]) -> u32;
type RecordPairFn = unsafe extern "C" fn(*mut [usize; 2], *const [u8; 16]) -> *mut [usize; 2];
type CommandFn = unsafe extern "C" fn(u32) -> u32;
type NoticeFn = unsafe extern "C" fn(u32);

/// `SaveData_IsAutoClipOpen(save, cat, idx)`.
unsafe extern "thiscall" fn is_open<const I: usize>(save: usize, cat: u32, idx: u32) -> u32 {
    let Some(o) = owner() else { return 0 };
    if let Some(Some(open)) = guarded(|| o.table.lock().is_open(cat, idx)) {
        return u32::from(open);
    }
    // SAFETY: the verified retail target of the patched call.
    unsafe { core::mem::transmute::<usize, IsOpenFn>(target(o, I))(save, cat, idx) }
}

/// `SaveProgress_SetAutoClipOpenBit(save, cat, idx, open)`.
unsafe extern "thiscall" fn open_write(save: usize, cat: u32, idx: u32, open: u32) -> u32 {
    let Some(o) = owner() else { return 0 };
    if let Some(Some(answer)) = guarded(|| o.table.lock().open_write(cat, idx, open != 0)) {
        return answer;
    }
    // SAFETY: as above.
    unsafe {
        core::mem::transmute::<usize, OpenWriteFn>(target(o, call::OPEN_WRITE))(
            save, cat, idx, open,
        )
    }
}

/// `SetBit32(bits, idx, value)` on a read mask.
unsafe extern "thiscall" fn read_write<const I: usize>(bits: usize, idx: u32, value: u32) {
    let Some(o) = owner() else { return };
    let save = save_progress(o);
    if guarded(|| o.table.lock().read_write(save, bits, idx, value)) == Some(true) {
        return;
    }
    // SAFETY: as above.
    unsafe { core::mem::transmute::<usize, SetBitFn>(target(o, I))(bits, idx, value) }
}

/// The first Datalog opening: check every entry against the game's record.
fn resolve(o: &Owner) {
    let pair = o.base + o.profile.record_pair as usize;
    let lookup = |name: &[u8; 16]| {
        let mut out = [0usize; 2];
        // SAFETY: the verified cdecl record lookup; `out` and `name` live
        // for the call.
        unsafe { core::mem::transmute::<usize, RecordPairFn>(pair)(&mut out, name) };
        let (record, mask) = if out[1] != 0 {
            (out[1], 0x7f)
        } else {
            (out[0], 0x3f)
        };
        let bits = LiveMemory.read_u32(record.checked_add(0x14)?)?;
        (record != 0).then_some((bits & 0xf, (bits >> 4) & mask))
    };
    super::resolve_once(o.table, &lookup, o.host.as_ref());
}

/// The category row's "any bit of 64" (`save + base + cat·8`).
unsafe extern "thiscall" fn row<const I: usize>(bits: usize) -> u32 {
    let Some(o) = owner() else { return 0 };
    let base = if I == call::ROW_VISIBLE {
        save::OPEN
    } else {
        save::EXISTS
    };
    let save = save_progress(o);
    let answer = guarded(|| {
        resolve(o);
        o.table.lock().row(save, bits, base)
    });
    // SAFETY: as above.
    let retail = || unsafe { core::mem::transmute::<usize, AnyBitFn>(target(o, I))(bits) };
    match answer.unwrap_or(Answer::Retail) {
        Answer::Is(b) => u32::from(b),
        Answer::OrRetail(true) => 1,
        Answer::OrRetail(false) | Answer::Retail => retail(),
    }
}

/// `SaveProgress_AutoClipCategoryHasNew(save, cat)`.
unsafe extern "thiscall" fn category_new<const I: usize>(save: usize, cat: u32) -> u32 {
    let Some(o) = owner() else { return 0 };
    let answer = guarded(|| o.table.lock().category_new(cat)).unwrap_or(Answer::Retail);
    // SAFETY: as above.
    let retail = || unsafe { core::mem::transmute::<usize, HasNewFn>(target(o, I))(save, cat) };
    match answer {
        Answer::Is(b) => u32::from(b),
        Answer::OrRetail(true) => 1,
        Answer::OrRetail(false) | Answer::Retail => retail(),
    }
}

/// `SaveProgress_AnyAutoClipCategoryHasNew(save)` for the pause menu.
unsafe extern "thiscall" fn pause_new(save: usize) -> u32 {
    let Some(o) = owner() else { return 0 };
    if guarded(|| o.table.lock().pause_new()) == Some(true) {
        return 1;
    }
    // SAFETY: as above.
    unsafe { core::mem::transmute::<usize, AnyBitFn>(target(o, call::PAUSE_NEW))(save) }
}

/// The entry NEW decision for the bridge.
extern "C" fn entry_new(cat: u32, idx: u32, show: u32) -> u32 {
    owner()
        .and_then(|o| guarded(|| o.table.lock().entry_new(cat, idx, show)))
        .unwrap_or(show)
}

/// The redirect of `call AutoClipListItem_SetNewMarker` (thiscall `(item,
/// show)`): the caller's frame holds cat `[ebp-0x24]`, idx `[ebp-0x30]` and
/// show `[ebp-0x1c]` (verified anchors). The effective `show` replaces the
/// pushed argument and the local (the caller's animation at `00959cbb`
/// reads it), then the game's function runs.
#[unsafe(naked)]
unsafe extern "C" fn entry_new_bridge() {
    core::arch::naked_asm!(
        "push ecx",
        "push dword ptr [esp+8]",
        "push dword ptr [ebp-0x30]",
        "push dword ptr [ebp-0x24]",
        "call {decide}",
        "add esp, 12",
        "pop ecx",
        "mov dword ptr [esp+4], eax",
        "mov dword ptr [ebp-0x1c], eax",
        "jmp dword ptr [{marker}]",
        decide = sym entry_new,
        marker = sym SET_NEW_MARKER,
    )
}

/// `AutoClip_FormatBodyPageKey(out, size, pair, page)`.
unsafe extern "C" fn page_key<const I: usize>(
    out: *mut u8,
    size: u32,
    pair: usize,
    page: u32,
) -> *mut u8 {
    let Some(o) = owner() else { return out };
    let entry = || {
        let new = LiveMemory.read_u32(pair + 4)? as usize;
        let (record, mask) = if new != 0 {
            (new, 0x7f)
        } else {
            (LiveMemory.read_u32(pair)? as usize, 0x3f)
        };
        let bits = LiveMemory.read_u32(record.checked_add(0x14)?)?;
        (record != 0).then_some((bits & 0xf, (bits >> 4) & mask))
    };
    let key = guarded(|| match entry() {
        Some((cat, idx)) => o.table.lock().page_key(cat, idx, page),
        None => PageKey::Retail,
    })
    .unwrap_or(PageKey::Retail);
    let original = target(o, I);
    // SAFETY: the verified cdecl formatter with the caller's buffer.
    let format =
        |page| unsafe { core::mem::transmute::<usize, PageKeyFn>(original)(out, size, pair, page) };
    match key {
        PageKey::Retail => format(page),
        PageKey::Page(p) => format(p),
        PageKey::Missing => {
            let n = registry::NO_PAGE.len().min(size as usize);
            if n > 0 && !out.is_null() {
                // SAFETY: the caller's buffer holds `size` bytes.
                unsafe {
                    core::ptr::copy_nonoverlapping(registry::NO_PAGE.as_ptr(), out, n);
                    *out.add(n - 1) = 0;
                }
            }
            out
        }
    }
}

/// `AutoClip_SetOpenFlagByName(name, open)`.
unsafe extern "C" fn set_by_name(name: *const [u8; 16], open: u32) -> u32 {
    let Some(o) = owner() else { return 0 };
    // SAFETY: the caller's Name16.
    if let Some(n) = unsafe { name.as_ref() }
        && let Some(Some(answer)) = guarded(|| {
            o.table
                .lock()
                .set_by_name(crate::ui::name_bytes(n), open != 0)
        })
    {
        return answer;
    }
    // SAFETY: as above.
    unsafe { core::mem::transmute::<usize, SetByNameFn>(target(o, call::SET_BY_NAME))(name, open) }
}

/// `AutoClip_IsOpenByName(name)`.
unsafe extern "C" fn get_by_name(name: *const [u8; 16]) -> u32 {
    let Some(o) = owner() else { return 0 };
    // SAFETY: the caller's Name16.
    if let Some(n) = unsafe { name.as_ref() }
        && let Some(Some(answer)) = guarded(|| o.table.lock().get_by_name(crate::ui::name_bytes(n)))
    {
        return answer;
    }
    // SAFETY: as above.
    unsafe { core::mem::transmute::<usize, GetByNameFn>(target(o, call::GET_BY_NAME))(name) }
}

pub(super) fn detours() -> [usize; call::COUNT] {
    [
        is_open::<{ call::IS_OPEN_COLLECT }> as IsOpenFn as usize,
        is_open::<{ call::IS_OPEN_LOCKED }> as IsOpenFn as usize,
        open_write as OpenWriteFn as usize,
        read_write::<{ call::READ_DETAIL }> as SetBitFn as usize,
        read_write::<{ call::READ_MARK_NEW }> as SetBitFn as usize,
        read_write::<{ call::READ_MARK_LIST }> as SetBitFn as usize,
        row::<{ call::ROW_VISIBLE }> as AnyBitFn as usize,
        row::<{ call::ROW_VISIBLE_DEBUG }> as AnyBitFn as usize,
        category_new::<{ call::CATEGORY_NEW_BUILD }> as HasNewFn as usize,
        category_new::<{ call::CATEGORY_NEW_REFRESH }> as HasNewFn as usize,
        category_new::<{ call::CATEGORY_NEW_ANY }> as HasNewFn as usize,
        pause_new as AnyBitFn as usize,
        entry_new_bridge as unsafe extern "C" fn() as usize,
        page_key::<{ call::PAGE_KEY_BODY }> as PageKeyFn as usize,
        page_key::<{ call::PAGE_KEY_DETAIL }> as PageKeyFn as usize,
        set_by_name as SetByNameFn as usize,
        get_by_name as GetByNameFn as usize,
    ]
}

/// Map (once) the Datalog section of `game`.
pub(super) fn view(game: u32) -> Result<&'static Section, SectionError> {
    let slot = (1..=3)
        .contains(&game)
        .then(|| &VIEWS[game as usize - 1])
        .ok_or(SectionError::Game(game))?;
    let mut at = slot.load(Ordering::Acquire);
    if at.is_null() {
        let name = section_name("datalog", LAYOUT, game, win::process_id());
        let (mapping, fresh) =
            win::map_shared_handle(&name, size_of::<Section>()).ok_or(SectionError::Section)?;
        // A racing first call's duplicate view and handle are released.
        at = crate::hub::publish_once(slot, fresh as *mut Section, |lost| {
            win::release_shared(mapping, lost as usize)
        });
    }
    // SAFETY: the mapped section (zero-filled when new: an empty table)
    // stays mapped for the process.
    Ok(unsafe { &*at })
}

fn anchor() -> usize {
    detours as fn() -> [usize; call::COUNT] as usize
}

/// The running game.
pub(crate) struct Live;

impl Process for Live {
    fn read(&self, image: Image, rva: u32, out: &mut [u8]) -> bool {
        // SAFETY: `Image::read` bounds-checks and refuses an unmapped range.
        unsafe { image.read(rva, out) }
    }

    fn write(&self, image: Image, rva: u32, bytes: &[u8]) -> bool {
        // SAFETY: verified patch sites (call operands and immediates).
        unsafe { image.write(rva, bytes) }
    }

    fn memory(&self) -> &dyn Memory {
        &LiveMemory
    }

    fn section(&self, game: u32) -> Result<&'static Section, SectionError> {
        view(game)
    }

    fn module(&self) -> usize {
        win::module_base(anchor())
    }

    fn detours(&self) -> [usize; call::COUNT] {
        detours()
    }

    fn pin(&self) -> bool {
        win::pin_module(anchor())
    }

    fn adopt(&self, owner: Owner) {
        SET_NEW_MARKER.store(
            owner.base + owner.profile.calls[call::ENTRY_NEW].target as usize,
            Ordering::Release,
        );
        let _ = OWNER.set(owner);
    }

    fn notice(&self, image: Image) -> bool {
        let Some(profile) = super::profiles::profile(1) else {
            return false;
        };
        // SAFETY: the verified cdecl `(command)` getter and `(index)` notice.
        unsafe {
            let unlocked: CommandFn = core::mem::transmute(image.address(profile.command_unlocked));
            if unlocked(8) == 0 {
                return false;
            }
            let post: NoticeFn = core::mem::transmute(image.address(profile.post_notice));
            post(1);
        }
        true
    }
}
