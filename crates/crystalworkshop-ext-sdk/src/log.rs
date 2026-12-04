//! Allocation-free log lines. Hooks run on the game's threads, often while
//! the game's allocator is mid-operation, so format into a fixed stack
//! buffer ([`Line`]) and hand the bytes to [`crate::host::Host::log_bytes`].
//!
//! A unit starts its lines with its [`Tag`] (`"drop changes 1.0.0: ..."`);
//! the SDK's lifecycle helpers ([`crate::image::Ledger`],
//! [`crate::sites::verify_logged`], [`crate::per_save::PerSave::open_in`],
//! [`crate::unit::Init::register_settings`]) do the same.
use core::fmt;
use core::sync::atomic::{AtomicU32, Ordering};

/// The environment variable through which the host publishes the most
/// verbose [`crate::abi::level`] it writes (`"0"` to `"3"`; absent or
/// anything else means [`crate::abi::level::INFO`]). Crux sets it from
/// `[log] level` in Crux.ini before it loads any unit, so a unit knows a
/// debug line would be dropped without formatting it. A host that does not
/// set it keeps debug lines off.
pub const LEVEL_ENV: &str = "CRUX_LOG_LEVEL";

const UNSET: u32 = u32::MAX;
static CEILING: AtomicU32 = AtomicU32::new(UNSET);
static OVERRIDDEN: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

std::thread_local! {
    static OVERRIDE: core::cell::Cell<u32> = const { core::cell::Cell::new(UNSET) };
}

/// The level named by `text` (`"0"` to `"3"`); anything else is
/// [`crate::abi::level::INFO`].
pub fn parse_level(text: &str) -> u32 {
    match text.trim().parse::<u32>() {
        Ok(level) if level <= crate::abi::level::DEBUG => level,
        _ => crate::abi::level::INFO,
    }
}

/// The most verbose level the host writes (read once from [`LEVEL_ENV`]
/// and cached; a unit that stores its [`crate::host::Host`] in a
/// [`crate::host::HostSlot`] reads it there, at `init`).
pub fn ceiling() -> u32 {
    if OVERRIDDEN.load(Ordering::Relaxed) {
        let level = OVERRIDE.with(core::cell::Cell::get);
        if level != UNSET {
            return level;
        }
    }
    let cached = CEILING.load(Ordering::Relaxed);
    if cached != UNSET {
        return cached;
    }
    let level = std::env::var(LEVEL_ENV).map_or(crate::abi::level::INFO, |v| parse_level(&v));
    CEILING.store(level, Ordering::Relaxed);
    level
}

/// Whether the host writes lines at `level`. Check it before building a
/// line that costs anything (an allocation, a lock, a memory read): a line
/// the host would drop should not be formatted at all.
pub fn enabled(level: u32) -> bool {
    level <= ceiling()
}

/// Overrides [`ceiling`] for the calling thread (`None` removes it); the
/// in-memory test host uses it, so tests on parallel threads do not share
/// one level.
pub(crate) fn set_thread_ceiling(level: Option<u32>) {
    OVERRIDDEN.store(true, Ordering::Relaxed);
    OVERRIDE.with(|cell| cell.set(level.unwrap_or(UNSET)));
}

/// Formats `args` on the stack and hands the bytes to `sink`, only when
/// the host writes lines at `level` ([`enabled`]): a filtered line is
/// never formatted and nothing is allocated either way. For code that
/// holds a raw [`crate::abi::LogFn`] instead of a [`crate::host::Host`].
pub fn write(sink: crate::abi::LogFn, level: u32, args: fmt::Arguments<'_>) {
    if !enabled(level) {
        return;
    }
    let line: Line<512> = line(args);
    // SAFETY: host contract: the line is readable for its length and the
    // host does not retain it.
    unsafe { sink(level, line.as_bytes().as_ptr(), line.len()) };
}

/// Where log lines go (`level` as [`crate::abi::level`]): a plain function,
/// such as the `log` of [`lifecycle!`](crate::lifecycle!).
pub type LogSink = fn(level: u32, line: &str);

/// How a unit names itself at the start of its log lines: `name version`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tag {
    /// The unit's log name (`"drop changes"`).
    pub name: &'static str,
    /// Its release (`"1.0.0"`).
    pub version: &'static str,
}

impl Tag {
    /// A tag; usable in a `const`.
    pub const fn new(name: &'static str, version: &'static str) -> Tag {
        Tag { name, version }
    }
}

impl fmt::Display for Tag {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {}", self.name, self.version)
    }
}

/// Default [`Line`] capacity.
pub const DEFAULT_LINE: usize = 192;

/// A truncating UTF-8 line of at most `N` bytes, built on the stack.
///
/// Writes never fail: text past the capacity is dropped at a char
/// boundary, so the line always stays valid UTF-8.
pub struct Line<const N: usize = DEFAULT_LINE> {
    buffer: [u8; N],
    len: usize,
}

impl<const N: usize> Line<N> {
    /// An empty line.
    pub const fn new() -> Self {
        Self {
            buffer: [0; N],
            len: 0,
        }
    }

    /// The bytes written so far.
    pub fn as_bytes(&self) -> &[u8] {
        self.buffer.get(..self.len).unwrap_or_default()
    }

    /// The text written so far.
    pub fn as_str(&self) -> &str {
        // Only whole chars are copied, so the prefix is valid UTF-8.
        core::str::from_utf8(self.as_bytes()).unwrap_or_default()
    }

    /// Bytes written.
    pub const fn len(&self) -> usize {
        self.len
    }

    /// Whether nothing was written.
    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }
}

impl<const N: usize> Default for Line<N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const N: usize> fmt::Write for Line<N> {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        let room = N - self.len;
        // Cut at a char boundary so the line stays valid UTF-8.
        let mut take = s.len().min(room);
        while !s.is_char_boundary(take) {
            take -= 1;
        }
        if let (Some(dst), Some(src)) = (
            self.buffer.get_mut(self.len..self.len + take),
            s.as_bytes().get(..take),
        ) {
            dst.copy_from_slice(src);
            self.len += take;
        }
        Ok(())
    }
}

impl<const N: usize> fmt::Display for Line<N> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Format `args` into a [`Line`] of the inferred capacity.
pub fn line<const N: usize>(args: fmt::Arguments<'_>) -> Line<N> {
    let mut out = Line::new();
    let _ = fmt::write(&mut out, args);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::fmt::Write as _;

    #[test]
    fn formats_and_truncates_at_char_boundaries() {
        let l: Line = line(format_args!("scene {} hp {}", 2, 1234));
        assert_eq!(l.as_bytes(), b"scene 2 hp 1234");
        assert_eq!(
            (l.as_str(), l.len(), l.is_empty()),
            ("scene 2 hp 1234", 15, false)
        );
        assert_eq!(l.to_string(), "scene 2 hp 1234");
        let long = "é".repeat(DEFAULT_LINE);
        let l: Line = line(format_args!("{long}"));
        assert_eq!(l.as_bytes().len(), DEFAULT_LINE);
        let l: Line = line(format_args!("x{long}"));
        assert_eq!(l.as_bytes().len(), DEFAULT_LINE - 1);
        assert!(core::str::from_utf8(l.as_bytes()).is_ok());
        assert!(Line::<4>::default().is_empty());
        let mut small = Line::<3>::new();
        small.write_str("abcd").unwrap();
        small.write_str("e").unwrap();
        assert_eq!(small.as_str(), "abc");
    }

    #[test]
    fn levels_parse_and_unknown_text_means_info() {
        assert_eq!(
            ["0", "1", " 2 ", "3", "4", "", "debug"].map(parse_level),
            [0, 1, 2, 3, 2, 2, 2]
        );
    }

    #[test]
    fn tags_show_name_and_version() {
        assert_eq!(
            Tag::new("hard mode", "1.4.0").to_string(),
            "hard mode 1.4.0"
        );
    }
}
