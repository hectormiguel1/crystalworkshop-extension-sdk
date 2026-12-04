//! One named shared section per process, for state every unit must see.
//!
//! Each mod DLL carries its own copy of this SDK, so a table that several
//! units use (the main-menu entries, the [`crate::hub`] points) cannot be
//! a `static`: it lives in a page-file-backed section named
//! [`section_name`] (`Local\crystalworkshop-ext-sdk.<kind>.<layout>.<game>.<pid>`),
//! created by the first unit that needs it and mapped by every later one.
//!
//! * The section holds a [`Shared<T>`]: a spin lock and the table. Every
//!   read and write goes through [`Shared::lock`]. Copy what you need and
//!   drop the [`Guard`] before calling into the game or another unit.
//! * A table starts with a [`Header`] (magic, layout, size, game).
//!   [`Header::prepare`] fills a fresh (all-zero) header and refuses a
//!   section that holds another layout or belongs to another game.
//! * The layout is part of the section name, so a unit built with another
//!   layout maps another section; the header check catches the rest.
//!
//! The menu registry ([`crate::menu::registry`]) keeps its own header
//! fields inline (its layout 1 is unchanged since 0.2) and uses
//! [`Shared`] and [`section_name`] from here.
use core::cell::UnsafeCell;
use core::fmt;
use core::sync::atomic::{AtomicU32, Ordering};

/// A spin lock and a table: the whole contents of one shared section.
#[repr(C)]
pub struct Shared<T> {
    lock: AtomicU32,
    table: UnsafeCell<T>,
}

// SAFETY: every access to `table` goes through `lock()`; shared tables
// hold only integers and byte arrays.
unsafe impl<T: Send> Sync for Shared<T> {}

/// Held lock; derefs to the table.
pub struct Guard<'a, T>(&'a Shared<T>);

impl<T> core::ops::Deref for Guard<'_, T> {
    type Target = T;
    fn deref(&self) -> &T {
        // SAFETY: the lock is held.
        unsafe { &*self.0.table.get() }
    }
}

impl<T> core::ops::DerefMut for Guard<'_, T> {
    fn deref_mut(&mut self) -> &mut T {
        // SAFETY: the lock is held, exclusively.
        unsafe { &mut *self.0.table.get() }
    }
}

impl<T> Drop for Guard<'_, T> {
    fn drop(&mut self) {
        self.0.lock.store(0, Ordering::Release);
    }
}

impl<T> Shared<T> {
    /// An unlocked, all-zero section (what a fresh mapping holds).
    ///
    /// # Safety
    /// All-zero bytes must be a valid `T` (integers and arrays of them).
    pub const unsafe fn zeroed() -> Shared<T> {
        // SAFETY: caller contract.
        unsafe { core::mem::zeroed() }
    }

    /// Take the lock (spinning, then yielding).
    pub fn lock(&self) -> Guard<'_, T> {
        let mut spins = 0u32;
        while self
            .lock
            .compare_exchange_weak(0, 1, Ordering::Acquire, Ordering::Relaxed)
            .is_err()
        {
            spins = spins.wrapping_add(1);
            if spins.is_multiple_of(64) {
                std::thread::yield_now();
            } else {
                core::hint::spin_loop();
            }
        }
        Guard(self)
    }
}

/// The first 16 bytes of a shared table.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Header {
    /// The table's magic once initialized.
    pub magic: u32,
    /// The table layout.
    pub layout: u32,
    /// `size_of` the whole section.
    pub size: u32,
    /// The game the section belongs to.
    pub game: u32,
}

/// Why a shared section cannot be used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SectionError {
    /// The section could not be created or mapped.
    Section,
    /// The section holds another layout (a unit built with another SDK).
    Layout {
        /// Its magic.
        magic: u32,
        /// Its layout.
        layout: u32,
        /// Its size.
        size: u32,
    },
    /// The section belongs to another game.
    Game(u32),
}

impl fmt::Display for SectionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SectionError::Section => f.write_str("the shared section could not be mapped"),
            SectionError::Layout {
                magic,
                layout,
                size,
            } => write!(
                f,
                "the shared section has another layout (magic {magic:#010x}, layout {layout}, {size} bytes)"
            ),
            SectionError::Game(game) => write!(f, "the shared section belongs to game {game}"),
        }
    }
}

impl Header {
    /// Initialize a fresh (all-zero) header, or check an initialized one
    /// against `magic`, `layout`, `size` and `game`. `Ok(true)`: it was
    /// fresh.
    pub fn prepare(
        &mut self,
        magic: u32,
        layout: u32,
        size: u32,
        game: u32,
    ) -> Result<bool, SectionError> {
        let fresh = *self == Header::default();
        if fresh {
            *self = Header {
                magic,
                layout,
                size,
                game,
            };
        }
        if (self.magic, self.layout, self.size) != (magic, layout, size) {
            return Err(SectionError::Layout {
                magic: self.magic,
                layout: self.layout,
                size: self.size,
            });
        }
        if self.game != game {
            return Err(SectionError::Game(self.game));
        }
        Ok(fresh)
    }
}

/// The section name of `kind` (`menu`, `hub`) at `layout` for `game` in
/// process `pid`, NUL-terminated UTF-16:
/// `Local\crystalworkshop-ext-sdk.<kind>.<layout>.<game>.<pid as 8 hex digits>`.
pub fn section_name(kind: &str, layout: u32, game: u32, pid: u32) -> Vec<u16> {
    format!("Local\\crystalworkshop-ext-sdk.{kind}.{layout}.{game}.{pid:08x}")
        .encode_utf16()
        .chain([0])
        .collect()
}

/// Copy `text` NUL-terminated into `out`, cut to fit (callers check the
/// length).
pub(crate) fn put(out: &mut [u8], text: &str) {
    out.fill(0);
    let n = text.len().min(out.len() - 1);
    out[..n].copy_from_slice(&text.as_bytes()[..n]);
}

#[cfg(test)]
#[path = "shared_tests.rs"]
mod tests;
