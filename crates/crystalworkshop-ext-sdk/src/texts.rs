//! A unit's own menu texts for Crux's Mod Settings menu (FINAL FANTASY
//! XIII, XIII-2 and LIGHTNING RETURNS).
//!
//! The menu shows no literal: it looks every string of a provider up in
//! the game's ZTR resources under `$ms` + the low 48 bits of the FNV-1a 64
//! hash of the English source ([`key`]), in the locale the game runs in. A
//! control whose text has no entry is hidden (and named in Crux's log),
//! never shown with a placeholder. A unit therefore ships its strings in
//! its own mod container for each game, in all eleven system locales
//! ([`LOCALES`]).
//!
//! [`required`] lists what the adapter will look up for a provider (plus
//! texts the unit itself looks up at run time); [`problems`] checks a
//! catalog against it and [`missing_in`] checks a built container's text
//! dump. LIGHTNING RETURNS has only eight text locales ([`LR_LOCALES`]):
//! [`problems_for`] and [`missing_for`] check the locales of one game
//! ([`locales`]), and [`cli`] is a unit's whole texts tool:
//!
//! ```no_run
//! // examples/my_unit_strings.rs: `my_unit_strings DUMP.tsv | --json`.
//! # const CATALOG: &[crystalworkshop_ext_sdk::texts::Entry] = &[];
//! fn main() -> std::process::ExitCode {
//!     use crystalworkshop_ext_sdk::{abi, texts};
//!     texts::cli(texts::locales(abi::GAME_LR), &["Gil"], CATALOG)
//! }
//! ```
//!
//! ```
//! use crystalworkshop_ext_sdk::texts;
//! assert_eq!(texts::key("Gil"), "$ms8b1998869903");
//! let catalog: &[texts::Entry] = &[("Gil", ["Gil", "Gil", "Gils", "Gil", "Guil", "Guiles", "ギル", "Гили", "金幣", "金币", "길"])];
//! assert!(texts::problems(&["Gil"], catalog).is_empty());
//! ```
use crate::abi::{GAME_LR, SettingsProvider};
use std::collections::BTreeSet;
use std::io::Write;
use std::process::ExitCode;

/// The eleven system locales, in catalog order.
pub const LOCALES: [&str; 11] = [
    "us", "uk", "fr", "gr", "it", "sp", "jp", "ru", "ch", "ck", "kr",
];

/// The eight text locales of LIGHTNING RETURNS, in catalog order: the game
/// stores uk, ru and ck as us, and ships no text for them.
pub const LR_LOCALES: [&str; 8] = ["us", "fr", "gr", "it", "sp", "jp", "ch", "kr"];

/// The text locales `game` looks texts up in: [`LR_LOCALES`] for LIGHTNING
/// RETURNS, all eleven [`LOCALES`] otherwise.
pub fn locales(game: u32) -> &'static [&'static str] {
    if game == GAME_LR {
        &LR_LOCALES
    } else {
        &LOCALES
    }
}

#[cfg(feature = "codepage")]
#[path = "texts_codepage.rs"]
mod codepage;
#[cfg(feature = "codepage")]
pub use codepage::{check_codepage, is_encodable};

/// One catalog entry: the English source and its text per [`LOCALES`].
pub type Entry = (&'static str, [&'static str; 11]);

/// `catalog` plus one entry per generated text id: for each `(id, source)`
/// of `ids` (a derived settings tree's `texts()`), the texts of `source`'s
/// entry under the key `id`. An id whose source has no entry is left out,
/// so [`problems`] reports it missing.
pub fn with_ids(catalog: &[Entry], ids: &[(&'static str, &'static str)]) -> Vec<Entry> {
    let mut out = catalog.to_vec();
    for &(id, source) in ids {
        if let Some((_, texts)) = catalog.iter().find(|(s, _)| *s == source) {
            out.push((id, *texts));
        }
    }
    out
}

/// The ZTR key of `source`: `$ms` + the low 48 bits of FNV-1a 64, as 12
/// lowercase hex digits. A ready-made id (`$` and at most 16 bytes, such as
/// a derived settings tree's `$md…` id) is its own key, as the menu treats it.
pub fn key(source: &str) -> String {
    if source.starts_with('$') && source.len() <= 16 {
        return source.to_owned();
    }
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for b in source.bytes() {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("$ms{:012x}", hash & 0xffff_ffff_ffff)
}

/// The `{N}` placeholders of `text`, sorted (with repeats).
pub fn placeholders(text: &str) -> Vec<u8> {
    let mut out: Vec<u8> = text
        .as_bytes()
        .windows(3)
        .filter(|w| w[0] == b'{' && w[1].is_ascii_digit() && w[2] == b'}')
        .map(|w| w[1])
        .collect();
    out.sort_unstable();
    out
}

/// What the XIII adapter looks up for `provider`, then `runtime`: the
/// provider name without a leading `FF13 ` (the adapter's short name) and
/// every [`crate::settings::menu_strings`] entry, without repeats.
///
/// # Safety
/// `provider` comes from [`crate::settings::Builder::finish`].
pub unsafe fn required(provider: &SettingsProvider, runtime: &[&'static str]) -> Vec<&'static str> {
    // SAFETY: caller contract.
    let menu = unsafe { crate::settings::menu_strings(provider) };
    let mut out: Vec<&'static str> = Vec::new();
    for s in menu.into_iter().chain(runtime.iter().copied()) {
        let s = s.strip_prefix("FF13 ").unwrap_or(s);
        if !s.is_empty() && !out.contains(&s) {
            out.push(s);
        }
    }
    out
}

/// Every `required` source missing from `catalog`, and every entry of a
/// required source with an empty locale or other placeholders than its
/// source. Empty when the catalog is complete.
pub fn problems(required: &[&str], catalog: &[Entry]) -> Vec<String> {
    problems_for(required, catalog, &LOCALES)
}

/// [`problems`] in `locales` only (a game's [`locales`]): the other
/// columns of an entry are not checked.
pub fn problems_for(required: &[&str], catalog: &[Entry], locales: &[&str]) -> Vec<String> {
    let mut out = Vec::new();
    for s in required {
        match catalog.iter().find(|(source, _)| source == s) {
            None => out.push(format!("missing: {s:?}")),
            Some((_, texts)) => {
                for (locale, t) in LOCALES.iter().zip(texts) {
                    if !locales.contains(locale) {
                        continue;
                    }
                    if t.is_empty() {
                        out.push(format!("{s:?}: empty {locale}"));
                    } else if placeholders(t)
                        != placeholders(if s.starts_with('$') { texts[0] } else { s })
                    {
                        out.push(format!("{s:?}: {locale} placeholders differ"));
                    }
                }
            }
        }
    }
    out
}

/// The `key locale (source)` of every required text a container lacks.
/// `rows` is a text dump, one `key<TAB>locale<TAB>text` row per line (the
/// shape of CrystalWorkshop's `query` output for `SELECT key, locale, text FROM
/// texts`); an empty text counts as missing, other lines are ignored.
pub fn missing_in(required: &[&str], rows: &str) -> Vec<String> {
    missing_for(required, rows, &LOCALES)
}

/// [`missing_in`] for `locales` only (a game's [`locales`]).
pub fn missing_for(required: &[&str], rows: &str, locales: &[&str]) -> Vec<String> {
    let have: BTreeSet<(&str, &str)> = rows
        .lines()
        .filter_map(|l| {
            let mut f = l.splitn(3, '\t');
            let (k, locale, text) = (f.next()?, f.next()?, f.next()?);
            (!text.trim().is_empty()).then_some((k, locale))
        })
        .collect();
    let mut out = Vec::new();
    for s in required {
        let k = key(s);
        for &locale in locales {
            if !have.contains(&(k.as_str(), locale)) {
                out.push(format!("{k} {locale} ({s:?})"));
            }
        }
    }
    out
}

/// The catalog as JSON lines, one `{"key","source","texts":{locale:text}}`
/// object per required entry (for container build tools).
pub fn json_lines(required: &[&str], catalog: &[Entry]) -> String {
    json_for(required, catalog, &LOCALES)
}

/// [`json_lines`] with the texts of `locales` only.
fn json_for(required: &[&str], catalog: &[Entry], locales: &[&str]) -> String {
    fn quote(s: &str) -> String {
        let mut out = String::from("\"");
        for c in s.chars() {
            match c {
                '"' => out.push_str("\\\""),
                '\\' => out.push_str("\\\\"),
                '\n' => out.push_str("\\n"),
                c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
                c => out.push(c),
            }
        }
        out.push('"');
        out
    }
    let mut out = String::new();
    for s in required {
        let Some((_, texts)) = catalog.iter().find(|(source, _)| source == s) else {
            continue;
        };
        let texts: Vec<String> = LOCALES
            .iter()
            .zip(texts)
            .filter(|(l, _)| locales.contains(l))
            .map(|(l, t)| format!("{}:{}", quote(l), quote(t)))
            .collect();
        out.push_str(&format!(
            "{{\"key\":{},\"source\":{},\"texts\":{{{}}}}}\n",
            quote(&key(s)),
            quote(s),
            texts.join(",")
        ));
    }
    out
}

/// A unit's texts tool over the process arguments (see [`run_cli`]): an
/// example's whole `main`.
pub fn cli(locales: &[&str], required: &[&str], catalog: &[Entry]) -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    let read = |path: &str| std::fs::read_to_string(path).ok();
    run_cli(
        &args,
        locales,
        required,
        catalog,
        &read,
        &mut std::io::stdout(),
        &mut std::io::stderr(),
    )
}

/// The texts tool: `args` are the program path and one argument.
///
/// * `--json` prints the catalog's `locales` as [`json_lines`] (the texts
///   to put in the container);
/// * `DUMP.tsv` (read with `read`; CrystalWorkshop's `query` output of
///   `SELECT key, locale, text FROM texts` for the built container) checks
///   the catalog ([`problems_for`]) and the dump ([`missing_for`]), prints
///   every problem to `err` and fails when there is one.
///
/// Lines start with the program's file stem.
pub fn run_cli(
    args: &[String],
    locales: &[&str],
    required: &[&str],
    catalog: &[Entry],
    read: &dyn Fn(&str) -> Option<String>,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> ExitCode {
    let name = args
        .first()
        .and_then(|p| std::path::Path::new(p).file_stem())
        .map_or("texts".into(), |s| s.to_string_lossy());
    let arg = args.get(1).map_or("", String::as_str);
    if arg == "--json" {
        let _ = write!(out, "{}", json_for(required, catalog, locales));
        return ExitCode::SUCCESS;
    }
    let Some(rows) = read(arg).filter(|_| !arg.is_empty()) else {
        let _ = writeln!(err, "usage: {name} DUMP.tsv | --json");
        return ExitCode::FAILURE;
    };
    let problems = problems_for(required, catalog, locales);
    let missing = missing_for(required, &rows, locales);
    for p in problems.iter().chain(&missing) {
        let _ = writeln!(err, "{name}: {p}");
    }
    if problems.is_empty() && missing.is_empty() {
        let _ = writeln!(
            out,
            "{name}: all {} texts present in {} locales",
            required.len(),
            locales.len()
        );
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

#[cfg(test)]
#[path = "texts_tests.rs"]
mod tests;
