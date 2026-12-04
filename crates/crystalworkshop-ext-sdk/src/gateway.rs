//! The script → unit gateway: game scripts ask a unit for a value.
//!
//! Retail scripts can call `Party.callPartyNative(op, version, query, a, b)`
//! (and `callPartyNativeEx`, with a string as well). Both natives reach
//! one cdecl entry, `Party_CallNative` (XIII `00b25b60`, six arguments
//! `op, version, query, a, b, string`, read from the retail executable 2026-10-25), which runs
//! the party manager's dispatcher `00b6f110` under its lock. The
//! dispatcher knows ops 1..=9; **any other op returns 0** (its result
//! starts at 0). The script receives the value as an int.
//!
//! The gateway is a [`crate::hub`] point ([`points::GATEWAY`]): the first
//! unit that opens it hooks `Party_CallNative`, every later unit chains.
//! A unit registers a **channel**, four printable ASCII characters used as
//! the op (`'CRUC'` = `0x43525543`, [`channel`]), with a [`Handler`]:
//!
//! * a call whose op is a registered channel is answered by its handler
//!   (exactly one handler per channel);
//! * any other op (the retail ops 1..=9, an unregistered channel) runs the
//!   retail code: **an unknown channel returns 0**, as without any mod.
//!
//! So a script can test for a unit by asking its probe query: 0 means
//! "not there" and the script keeps its retail behaviour.
//!
//! ```no_run
//! use crystalworkshop_ext_sdk::gateway::{self, Call};
//! use crystalworkshop_ext_sdk::image::Code;
//! use crystalworkshop_ext_sdk::sites::Memory;
//! use crystalworkshop_ext_sdk::unit::{Init, InitResult};
//!
//! /// `Party.callPartyNative(0x43525543, 1, query, 0, 0)` in a script.
//! fn crucible(call: &Call) -> i32 {
//!     match (call.version, call.query) {
//!         (1, 0) => gateway::channel(*b"CRU1") as i32, // the probe
//!         (1, 1) => 1,                                  // "finished"
//!         _ => -1,
//!     }
//! }
//!
//! /// In `init`, over the live image (`win::LiveCode`, `win::LiveMemory`).
//! fn start(init: &Init, code: &dyn Code, memory: &dyn Memory) -> InitResult {
//!     match gateway::open(init, code, memory, &[(*b"CRUC", crucible)]) {
//!         Ok(role) => init.host().info(format_args!("my unit: gateway {role:?}")),
//!         Err(why) => init.host().warn(format_args!("my unit: no gateway: {why}")),
//!     }
//!     Ok(())
//! }
//! ```
//!
//! On shutdown call [`close`].
//!
//! A unit that installs its own MinHook set (all or nothing) can take the
//! gateway into that set: [`Unit::claim`] the [`point`], include the hook
//! when the role is [`Role::Install`] (detour [`detour`]), then
//! [`crate::hub::Claim::commit`] and [`register`].
//!
//! Handlers run on the script thread, under no lock; keep them short. A
//! panic is caught and the call goes to the retail code.
//!
//! XIII-2 and LIGHTNING RETURNS: [`point`] has named slots for them but no
//! verified entry yet; [`open`] answers [`HubError::Unsupported`].
use crate::abi::{GAME_LR, GAME_XIII, GAME_XIII_2};
use crate::host::Host;
use crate::hub::{HubError, KeyText, Point, Role, Unit, points};
use crate::image::Code;
use crate::sites::{Memory, Site, SiteKind};
use crate::unit::Init;
use core::ffi::c_void;
use core::sync::atomic::{AtomicUsize, Ordering};
use std::panic::{AssertUnwindSafe, catch_unwind};

/// One gateway call, as every handler receives it (C ABI: the owner may
/// be another unit, built with another compiler).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Call {
    /// `size_of::<Call>()`.
    pub size: u32,
    /// The op: the channel.
    pub channel: u32,
    /// The script's second argument (by convention a protocol version).
    pub version: u32,
    /// The third (a query).
    pub query: u32,
    /// The fourth.
    pub a: u32,
    /// The fifth.
    pub b: u32,
    /// `callPartyNativeEx`'s string (an empty string otherwise).
    pub string: usize,
}

impl Call {
    /// A call record.
    pub const fn new(
        channel: u32,
        version: u32,
        query: u32,
        a: u32,
        b: u32,
        string: usize,
    ) -> Call {
        Call {
            size: size_of::<Call>() as u32,
            channel,
            version,
            query,
            a,
            b,
            string,
        }
    }
}

/// A channel's handler: the int the script receives.
pub type Handler = fn(&Call) -> i32;

/// The op of a channel name (`b"CRUC"` → `0x43525543`).
pub const fn channel(name: [u8; 4]) -> u32 {
    crate::hub::fourcc(name)
}

/// Whether `value` is a channel: four printable ASCII characters
/// (`0x21..=0x7e`), never a retail op.
pub fn valid_channel(value: u32) -> bool {
    value
        .to_be_bytes()
        .iter()
        .all(|c| (0x21..=0x7e).contains(c))
}

/// `Party_CallNative` (XIII `00b25b60`), verified against the retail
/// executable 2026-10-25 (`/ffxiiiimg.exe`, image base `00400000`): `push ebp; mov
/// ebp, esp`, the six cdecl arguments pushed again, `call 00b6c820`
/// (the locked dispatch), `add esp, 0x18; pop ebp; ret`.
const XIII_BYTES: [u8; 32] = [
    0x55, 0x8b, 0xec, 0x8b, 0x45, 0x1c, 0x50, 0x8b, 0x4d, 0x18, 0x51, 0x8b, 0x55, 0x14, 0x52, 0x8b,
    0x45, 0x10, 0x50, 0x8b, 0x4d, 0x0c, 0x51, 0x8b, 0x55, 0x08, 0x52, 0xe8, 0xa0, 0x6c, 0x04, 0x00,
];

/// The XIII Steam gateway point.
pub const XIII: Point = Point {
    id: points::GATEWAY,
    site: Site {
        name: "Party_CallNative",
        rva: 0x0072_5b60,
        bytes: &XIII_BYTES,
        kind: SiteKind::Hook,
    },
};

/// The gateway point of `game` (`None`: not located for that game).
pub fn point(game: u32) -> Option<&'static Point> {
    match game {
        GAME_XIII => Some(&XIII),
        // Named slots: the XIII-2 and LIGHTNING RETURNS party gateways are
        // not located yet.
        GAME_XIII_2 | GAME_LR => None,
        _ => None,
    }
}

/// This unit's dispatch: the [`Handler`] in `user` answers the [`Call`].
unsafe extern "C" fn dispatch(args: *const c_void, user: usize, answer: *mut i32) -> i32 {
    // SAFETY: the owner passes its call record, valid for the call.
    let Some(call) = (unsafe { args.cast::<Call>().as_ref() }) else {
        return 0;
    };
    if (call.size as usize) < size_of::<Call>() || user == 0 || answer.is_null() {
        return 0;
    }
    // SAFETY: `user` was stored from a `Handler` by this unit's `register`.
    let handler = unsafe { core::mem::transmute::<usize, Handler>(user) };
    match catch_unwind(AssertUnwindSafe(|| handler(call))) {
        Ok(value) => {
            // SAFETY: checked non-null; the owner's answer slot.
            unsafe { *answer = value };
            1
        }
        Err(_) => 0,
    }
}

/// Register `handler` for the channel `name` (the gateway must be open:
/// see [`open`]).
pub fn register(unit: &Unit, name: [u8; 4], handler: Handler) -> Result<(), HubError> {
    let key = channel(name);
    if !valid_channel(key) {
        return Err(HubError::Key(key));
    }
    unit.subscribe(points::GATEWAY, key, true, dispatch, handler as usize)
}

/// Remove this unit's handler of channel `name`.
pub fn unregister(unit: &Unit, name: [u8; 4]) -> bool {
    unit.unsubscribe(points::GATEWAY, channel(name)) > 0
}

/// The handler's answer to `call` (`None`: the retail code runs).
pub fn answer(unit: &Unit, call: &Call) -> Option<i32> {
    if !valid_channel(call.channel) {
        return None;
    }
    // SAFETY: a `Call`, what gateway subscribers read, borrowed for the call.
    unsafe { unit.offer(points::GATEWAY, call.channel, (call as *const Call).cast()) }
}

/// The SDK's owner detour for `Party_CallNative` (32-bit Windows; 0
/// elsewhere).
pub fn detour() -> usize {
    #[cfg(all(windows, target_arch = "x86"))]
    {
        native::detour()
    }
    #[cfg(not(all(windows, target_arch = "x86")))]
    {
        0
    }
}

/// The trampoline [`open`] installs into.
pub static TRAMPOLINE: AtomicUsize = AtomicUsize::new(0);

/// The hook [`open_with`] installed: its target and trampoline slot (one
/// per DLL; per thread off the game, where a thread is a process).
type Opened = Option<(usize, &'static AtomicUsize)>;

#[cfg(all(windows, target_arch = "x86"))]
fn opened(f: impl FnOnce(&mut Opened) -> Opened) -> Opened {
    static OPENED: std::sync::Mutex<Opened> = std::sync::Mutex::new(None);
    f(&mut OPENED.lock().unwrap_or_else(|e| e.into_inner()))
}

#[cfg(not(all(windows, target_arch = "x86")))]
fn opened(f: impl FnOnce(&mut Opened) -> Opened) -> Opened {
    thread_local! {
        static OPENED: core::cell::RefCell<Opened> = const { core::cell::RefCell::new(None) };
    }
    OPENED.with(|o| f(&mut o.borrow_mut()))
}

/// Open the gateway in `init` (hook it, or chain to its owner) and
/// register `channels`; logs the outcome. On failure nothing stays
/// hooked or registered.
pub fn open(
    init: &Init,
    code: &dyn Code,
    memory: &dyn Memory,
    channels: &[([u8; 4], Handler)],
) -> Result<Role, HubError> {
    let unit = Unit::live(init.host().game())?;
    open_with(init, &unit, code, memory, detour(), &TRAMPOLINE, channels)
}

fn names(channels: &[([u8; 4], Handler)]) -> String {
    let all: Vec<String> = channels
        .iter()
        .map(|c| KeyText(channel(c.0)).to_string())
        .collect();
    all.join(", ")
}

/// [`open`] with an explicit hub view, owner detour and trampoline slot.
pub fn open_with(
    init: &Init,
    unit: &Unit,
    code: &dyn Code,
    memory: &dyn Memory,
    detour: usize,
    trampoline: &'static AtomicUsize,
    channels: &[([u8; 4], Handler)],
) -> Result<Role, HubError> {
    let host = init.host();
    let result = open_steps(init, unit, code, memory, detour, trampoline, channels);
    match &result {
        Ok(Role::Install) => host.info(format_args!(
            "crystalworkshop-ext-sdk gateway: Party_CallNative @ {:#010x} hooked; channels {}",
            host.image().address(XIII.site.rva),
            names(channels)
        )),
        Ok(_) => host.info(format_args!(
            "crystalworkshop-ext-sdk gateway: chained to the unit at {:#010x}; channels {}",
            unit.record(points::GATEWAY)
                .ok()
                .flatten()
                .map_or(0, |r| r.owner),
            names(channels)
        )),
        Err(why) => host.warn(format_args!(
            "crystalworkshop-ext-sdk gateway: not installed ({why}); scripts get the retail answer 0"
        )),
    }
    result
}

fn open_steps(
    init: &Init,
    unit: &Unit,
    code: &dyn Code,
    memory: &dyn Memory,
    detour: usize,
    trampoline: &'static AtomicUsize,
    channels: &[([u8; 4], Handler)],
) -> Result<Role, HubError> {
    let game = init.host().game();
    let unsupported = HubError::Unsupported {
        point: points::GATEWAY,
        game,
    };
    let point = point(game).ok_or(unsupported)?;
    if detour == 0 {
        return Err(unsupported);
    }
    let claim = unit.claim(point, init.host().image(), code, memory)?;
    if claim.role() == Role::Install {
        let spec = crate::hooks::HookSpec {
            target: claim.target(),
            detour,
            original: trampoline,
        };
        init.install_hooks(&[spec]).map_err(HubError::Hook)?;
        opened(|o| o.replace((claim.target(), trampoline)));
        if let Err(e) = claim.commit(detour, trampoline.load(Ordering::Acquire)) {
            remove_opened(init.host());
            return Err(e);
        }
    }
    for (name, handler) in channels {
        if let Err(e) = register(unit, *name, *handler) {
            unit.release();
            if claim.role() == Role::Install {
                remove_opened(init.host());
            }
            return Err(e);
        }
    }
    Ok(claim.role())
}

/// Shutdown: remove this unit's channels, give up ownership and remove
/// the hook [`open`] installed (when this unit owned the point).
pub fn close(host: &Host, unit: &Unit) {
    if unit.release().points > 0 {
        remove_opened(host);
    }
}

/// Disable and remove the hook [`open_with`] installed, if any.
fn remove_opened(host: &Host) {
    if let (Some((target, slot)), Some(control)) = (opened(Option::take), host.hooks()) {
        let _ = control.disable(target);
        let _ = control.remove(target);
        slot.store(0, Ordering::Release);
    }
}

#[cfg(all(windows, target_arch = "x86"))]
#[path = "gateway_native.rs"]
mod native;

#[cfg(test)]
#[path = "gateway_tests.rs"]
mod tests;
