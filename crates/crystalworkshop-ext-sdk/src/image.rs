//! The game's loaded main image (`game_base`, `game_size`): RVA bounds and,
//! on Windows, bounded reads and `VirtualProtect` code writes.
//!
//! A unit that rewrites verified sites reads and writes through [`Code`]
//! (the live image, `win::LiveCode`, in the DLL; [`crate::testing::FakeImage`]
//! in tests) and keeps what it wrote in a [`Ledger`]: a group of patches
//! is written all or nothing, and shutdown puts back every site that
//! still holds the unit's bytes.
//!
//! ```
//! use crystalworkshop_ext_sdk::image::{Code, Ledger};
//! use crystalworkshop_ext_sdk::log::Tag;
//! use crystalworkshop_ext_sdk::testing::FakeImage;
//! fn log(_level: u32, _line: &str) {}
//! static PATCHES: Ledger = Ledger::new(Tag::new("my unit", "1.0.0"), log);
//! let code = FakeImage::new();
//! code.put(0x1000, &[0x8b, 0x45, 0x08, 0x90, 0x90]);
//! assert_eq!(PATCHES.write_group(&code, &[(0x1000, vec![0xe9, 0, 0, 0, 0])]), Ok(()));
//! assert!(PATCHES.restore_all(&code));
//! assert_eq!(code.get(0x1000, 5), [0x8b, 0x45, 0x08, 0x90, 0x90]);
//! ```
use crate::abi::level;
use crate::log::{LogSink, Tag};
use std::sync::{Mutex, MutexGuard};

/// The main executable's mapped image.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Image {
    /// Load address (`HostContext::game_base`).
    pub base: usize,
    /// `SizeOfImage` (`HostContext::game_size`).
    pub size: usize,
}

impl Image {
    /// Whether `rva..rva + len` lies inside the image.
    pub const fn contains(&self, rva: u32, len: usize) -> bool {
        match (rva as usize).checked_add(len) {
            Some(end) => end <= self.size,
            None => false,
        }
    }

    /// Whether the absolute `address` lies inside the image.
    pub const fn holds(&self, address: usize) -> bool {
        address >= self.base && address - self.base < self.size
    }

    /// The absolute address of `rva`.
    pub const fn address(&self, rva: u32) -> usize {
        self.base.wrapping_add(rva as usize)
    }
}

#[cfg(windows)]
impl Image {
    /// Copy `out.len()` bytes at `rva`; `false` outside the image or when
    /// that range is not committed readable memory.
    ///
    /// # Safety
    /// A `true` result copied `out.len()` bytes from `base + rva`. An
    /// unmapped or unreadable range returns `false` and does not fault.
    pub unsafe fn read(&self, rva: u32, out: &mut [u8]) -> bool {
        if !self.contains(rva, out.len()) {
            return false;
        }
        let at = self.address(rva);
        // `game_base`/`game_size` can name an image this process does not
        // have mapped (ASLR, or a test host at the retail preferred base).
        // Probe before the copy so that is a failed read, not an access
        // violation.
        if !crate::win::readable(at, out.len()) {
            return false;
        }
        // SAFETY: `readable` proved `at` is committed and readable for `out`.
        unsafe { core::ptr::copy_nonoverlapping(at as *const u8, out.as_mut_ptr(), out.len()) };
        true
    }

    /// Write `bytes` at `rva` through a temporary `PAGE_EXECUTE_READWRITE`
    /// window, restore the protection and flush the instruction cache.
    /// `false` outside the image or when the protection cannot be changed.
    ///
    /// # Safety
    /// `base..base + size` must be the mapped image, and the bytes must be
    /// verified code/data no other thread executes mid-write.
    pub unsafe fn write(&self, rva: u32, bytes: &[u8]) -> bool {
        if !self.contains(rva, bytes.len()) {
            return false;
        }
        // SAFETY: caller contract.
        unsafe { crate::win::write_code(self.address(rva), bytes) }
    }
}

/// Reads and writes of the loaded image by RVA (live memory in the DLL, a
/// buffer in tests).
pub trait Code {
    /// Copy `out.len()` bytes at `rva`; `false` when not readable.
    fn read(&self, rva: u32, out: &mut [u8]) -> bool;
    /// Write `bytes` at `rva` (code: protection changed and restored);
    /// `false` when it could not be written.
    fn write(&self, rva: u32, bytes: &[u8]) -> bool;
}

/// One rewrite: the site's RVA and the unit's bytes.
pub type Patch = (u32, Vec<u8>);

/// One rewritten site.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Written {
    rva: u32,
    before: Vec<u8>,
    ours: Vec<u8>,
}

/// The sites a unit rewrote, with the bytes they held before; usable in a
/// `static`. Problems are logged to the unit's sink, after its [`Tag`].
pub struct Ledger {
    tag: Tag,
    log: LogSink,
    written: Mutex<Vec<Written>>,
}

impl Ledger {
    /// An empty ledger logging to `log`.
    pub const fn new(tag: Tag, log: LogSink) -> Ledger {
        Ledger {
            tag,
            log,
            written: Mutex::new(Vec::new()),
        }
    }

    fn written(&self) -> MutexGuard<'_, Vec<Written>> {
        self.written.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Write `patches` in order, each after reading what the site holds.
    /// All or nothing: when a site cannot be read or written, the group's
    /// earlier sites get their bytes back and the site's RVA is returned
    /// (a failed put-back is logged).
    pub fn write_group(&self, code: &dyn Code, patches: &[Patch]) -> Result<(), u32> {
        let mut done: Vec<Written> = Vec::new();
        for (rva, ours) in patches {
            let mut before = vec![0u8; ours.len()];
            if !code.read(*rva, &mut before) || !code.write(*rva, ours) {
                for w in done.iter().rev() {
                    if !code.write(w.rva, &w.before) {
                        (self.log)(
                            level::ERROR,
                            &format!("{}: rollback at RVA {:#x} failed", self.tag, w.rva),
                        );
                    }
                }
                return Err(*rva);
            }
            done.push(Written {
                rva: *rva,
                before,
                ours: ours.clone(),
            });
        }
        self.written().extend(done);
        Ok(())
    }

    /// Put back every site that still holds the unit's bytes, newest first
    /// (another writer's bytes stay), and empty the ledger; `false` when a
    /// site could not be written back (logged).
    pub fn restore_all(&self, code: &dyn Code) -> bool {
        let mut ok = true;
        let mut list = self.written();
        while let Some(w) = list.pop() {
            let mut now = vec![0u8; w.ours.len()];
            if code.read(w.rva, &mut now) && now == w.ours && !code.write(w.rva, &w.before) {
                ok = false;
                (self.log)(
                    level::ERROR,
                    &format!(
                        "{}: the site at RVA {:#x} could not be restored",
                        self.tag, w.rva
                    ),
                );
            }
        }
        ok
    }

    /// Sites written and not restored.
    pub fn len(&self) -> usize {
        self.written().len()
    }

    /// Whether no site is written.
    pub fn is_empty(&self) -> bool {
        self.written().is_empty()
    }

    /// Forget every written site without touching the image (tests).
    pub fn forget(&self) {
        self.written().clear();
    }
}

#[cfg(test)]
#[path = "image_tests.rs"]
mod tests;
