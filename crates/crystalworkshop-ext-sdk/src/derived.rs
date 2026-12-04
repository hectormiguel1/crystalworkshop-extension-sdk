//! Support code for `#[derive(Settings)]`. A derived struct compiles to a
//! const [`Group`] (its fields as plain data); the root also gets a [`Root`]
//! (settings id, unit, game, records). From those the SDK builds, at run
//! time, the adapter of each record ([`Record`] per save, [`Global`] global), the in-game rows
//! ([`rows`]) and the text-id table ([`texts`]); at compile time it checks
//! the tree ([`check`]) and builds the manifest bytes ([`manifest`]) that
//! [`crate::manifest`] decodes.
//!
//! Text ids: the label and help of every value row and group are looked up
//! under `$md` + 12 hex digits of FNV-1a 64 over
//! `settings id \0 struct name \0 field \0 role` ([`text_id`]); renaming the
//! settings id, a struct or a field changes its ids. Status labels, display
//! affixes and choice options keep their English text.
use crate::abi;
use crate::param::Param;
use crate::per_save::{Adapter, Body, Params};
use crate::settings::Builder;
use std::borrow::Cow;
use std::sync::OnceLock;

#[path = "derived_encode.rs"]
mod encode;
#[path = "derived_global.rs"]
mod global;
#[path = "derived_table.rs"]
mod table;
#[path = "derived_check.rs"]
mod validate;
pub use encode::{manifest, manifest_len};
pub use global::Global;
pub use validate::check;

/// Why [`check`] refuses a tree (compile errors of `#[derive(Settings)]`).
#[path = "derived_error.rs"]
pub mod error;

/// Field type of a status row (`#[setting(status = f, label = "...")]`).
#[derive(Clone, Copy, Debug, Default)]
pub struct Status;

/// Implemented by `#[derive(Settings)]`.
pub trait SettingsGroup {
    /// The struct's fields as const data.
    const GROUP: Group;
}

/// A derived struct: its name and fields.
#[derive(Clone, Copy, Debug)]
pub struct Group {
    /// The struct's name (an input of its fields' text ids).
    pub name: &'static str,
    /// Its fields, in declaration order.
    pub nodes: &'static [Node],
}

/// One field of a derived struct.
#[derive(Clone, Copy, Debug)]
pub struct Node {
    /// The field's name: row id, section id segment, text-id input.
    pub field: &'static str,
    /// English label ("" = none).
    pub label: &'static str,
    /// English help ("" = none).
    pub help: &'static str,
    /// Presentation flags (`abi::SETTING_ADVANCED`, `settings::SETTING_COLLAPSED`, ...; 0 = none).
    pub presentation: u32,
    /// What the field is.
    pub kind: Kind,
}

/// What a field is.
#[derive(Clone, Copy, Debug)]
pub enum Kind {
    /// A nested struct: a group (one in-game section).
    Group(&'static Group),
    /// A stored value.
    Leaf(Leaf),
    /// A status row and its text.
    Status(fn() -> Cow<'static, str>),
}

/// A stored value.
#[derive(Clone, Copy, Debug)]
pub struct Leaf {
    /// The value's static.
    pub param: fn() -> &'static Param,
    /// Stored key.
    pub key: &'static str,
    /// Default.
    pub default: i64,
    /// Smallest value.
    pub min: i64,
    /// Largest value.
    pub max: i64,
    /// Stored position in its record (ignored for the flag).
    pub at: u16,
    /// Index of its record in [`Root::records`].
    pub record: u8,
    /// The record's flag byte bit 1 (Enabled), not a packed field.
    pub flag: bool,
    /// A `bool` field (a checkbox).
    pub bool_kind: bool,
    /// Has a row (`#[setting(label = ...)]`).
    pub shown: bool,
    /// Row step (integer rows).
    pub step: u32,
    /// Prefix, suffix and decimals of an integer row.
    pub display: Option<Display>,
    /// Choice options (English), one per value from 0.
    pub options: &'static [&'static str],
    /// The row is enabled only while this returns true (game-only rule).
    pub enabled_when: Option<fn() -> bool>,
    /// The row's raw in-game state (`abi::SETTING_VISIBLE`, plus
    /// `abi::SETTING_ENABLED`; 0 hides it), passed to the menu unchanged
    /// (game-only rule; the derive allows it or `enabled_when`, not both).
    pub state: Option<fn() -> u32>,
    /// This checkbox switches its group on and off.
    pub switch: bool,
}

/// Prefix, suffix and decimals of a numeric row.
#[derive(Clone, Copy, Debug)]
pub struct Display {
    /// Prefix (English, <= 24 bytes).
    pub prefix: &'static str,
    /// Suffix (English, <= 24 bytes).
    pub suffix: &'static str,
    /// Decimals, 0..=6.
    pub decimals: u8,
}

/// One stored record of a tree.
#[derive(Clone, Copy, Debug)]
pub struct RecordSpec {
    /// Per save: the unit id its region is named after (`<unit>.per_save`);
    /// global: the full region id.
    pub unit: &'static str,
    /// Record version, 0..=63 (global: the packed format byte).
    pub version: u8,
    /// `Some` for a global record (one host region, no per-save header).
    pub global: Option<GlobalSpec>,
}

/// What a global record adds to its [`RecordSpec`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GlobalSpec {
    /// The region schema (host region metadata), above 0.
    pub schema: u32,
}

/// The root of a settings tree.
#[derive(Clone, Copy, Debug)]
pub struct Root {
    /// The tree's stable id (presets and text ids).
    pub settings_id: &'static str,
    /// The unit id.
    pub unit: &'static str,
    /// The one game (`abi::GAME_XIII`, `GAME_XIII_2` or `GAME_LR`).
    pub game: u32,
    /// Its records, in index order.
    pub records: &'static [RecordSpec],
    /// The root struct's group.
    pub group: &'static Group,
}

impl Root {
    /// The tree's in-game rows appended to `b` (a `settings!` `controls`).
    pub fn rows(&self, b: Builder) -> Builder {
        rows(b, self.settings_id, self.group, "")
    }
}

const FNV64_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV64_PRIME: u64 = 0x0000_0100_0000_01b3;
const HEX: &[u8; 16] = b"0123456789abcdef";

const fn fnv64(mut hash: u64, bytes: &[u8]) -> u64 {
    let mut i = 0;
    while i < bytes.len() {
        hash ^= bytes[i] as u64;
        hash = hash.wrapping_mul(FNV64_PRIME);
        i += 1;
    }
    hash
}

const fn tagged(tag: &[u8; 3], hash: u64) -> [u8; 15] {
    let mut out = [0u8; 15];
    out[0] = tag[0];
    out[1] = tag[1];
    out[2] = tag[2];
    let v = hash & 0xffff_ffff_ffff;
    let mut i = 0;
    while i < 12 {
        out[3 + i] = HEX[((v >> (44 - 4 * i)) & 0xf) as usize];
        i += 1;
    }
    out
}

/// The text id of `role` (`"label"` or `"help"`) of `field` in struct
/// `owner` of the tree `settings_id` (see the module docs).
pub const fn text_id(settings_id: &str, owner: &str, field: &str, role: &str) -> [u8; 15] {
    let mut h = fnv64(FNV64_OFFSET, settings_id.as_bytes());
    h = fnv64(h, &[0]);
    h = fnv64(h, owner.as_bytes());
    h = fnv64(h, &[0]);
    h = fnv64(h, field.as_bytes());
    h = fnv64(h, &[0]);
    h = fnv64(h, role.as_bytes());
    tagged(b"$md", h)
}

/// The ZTR key the menu looks an English `source` up under (the same as
/// [`crate::texts::key`] for a source that is not an id).
pub const fn ztr_key(source: &str) -> [u8; 15] {
    tagged(b"$ms", fnv64(FNV64_OFFSET, source.as_bytes()))
}

/// [`text_id`] as a `String`.
pub fn text_id_string(settings_id: &str, owner: &str, field: &str, role: &str) -> String {
    String::from_utf8_lossy(&text_id(settings_id, owner, field, role)).into_owned()
}

/// `abi::SETTING_VISIBLE`, plus `abi::SETTING_ENABLED` when `on`.
pub fn state_of(on: bool) -> u32 {
    abi::SETTING_VISIBLE | if on { abi::SETTING_ENABLED } else { 0 }
}

/// What a field with a negative `min` adds to its value to keep it in a
/// [`Param`] (`-min`; 0 when `min >= 0`). The static holds `value + bias`,
/// so for a negative `min` the stored bits `value - min` equal
/// `param.get()`.
pub const fn bias(min: i64) -> i64 {
    if min < 0 { -min } else { 0 }
}

fn id_or_empty(settings_id: &str, owner: &str, field: &str, role: &str, english: &str) -> String {
    if english.is_empty() {
        String::new()
    } else {
        text_id_string(settings_id, owner, field, role)
    }
}

/// The rows of `group` appended to `b`; `prefix` is the section id of the
/// enclosing group ("" at the root).
pub fn rows(b: Builder, settings_id: &'static str, group: &'static Group, prefix: &str) -> Builder {
    let mut b = b;
    for node in group.nodes {
        match node.kind {
            Kind::Status(f) => {
                b = b.status(node.field, node.label, f);
                if node.presentation != 0 {
                    b = b.presentation(node.presentation);
                }
            }
            Kind::Leaf(l) if !l.shown => {}
            Kind::Leaf(l) => {
                let label = id_or_empty(settings_id, group.name, node.field, "label", node.label);
                let help = id_or_empty(settings_id, group.name, node.field, "help", node.help);
                let param = (l.param)();
                if !l.options.is_empty() {
                    b = b.param_combo(node.field, &label, &help, l.options, param);
                } else if l.bool_kind {
                    b = b.param_checkbox(node.field, &label, &help, param);
                } else if l.min < 0 {
                    let shift = bias(l.min);
                    b = b.integer(
                        node.field,
                        &label,
                        &help,
                        (l.min as i32, l.max as i32, l.step as i32),
                        move || (i64::from(param.get()) - shift) as i32,
                        move |v| {
                            param.set((i64::from(v) + shift) as u32);
                        },
                    );
                } else {
                    b = b.param_integer(node.field, &label, &help, l.step, param);
                }
                if let Some(d) = l.display {
                    b = b.display(d.prefix, d.suffix, u32::from(d.decimals));
                }
                if let Some(f) = l.state {
                    b = b.state(f);
                } else if let Some(f) = l.enabled_when {
                    b = b.state(move || state_of(f()));
                }
                if node.presentation != 0 {
                    b = b.presentation(node.presentation);
                }
            }
            Kind::Group(c) => {
                let id = if prefix.is_empty() {
                    node.field.to_owned()
                } else {
                    format!("{prefix}.{}", node.field)
                };
                b = b.section(
                    &id,
                    &id_or_empty(settings_id, group.name, node.field, "label", node.label),
                    &id_or_empty(settings_id, group.name, node.field, "help", node.help),
                );
                if node.presentation != 0 {
                    b = b.presentation(node.presentation);
                }
                b = rows(b, settings_id, c, &id);
            }
        }
    }
    b
}

/// Every `(text id, English)` pair of `group`'s rows, in row order (labels
/// and helps with English text of groups and shown values).
pub fn texts(settings_id: &'static str, group: &'static Group) -> Vec<(String, &'static str)> {
    let mut out = Vec::new();
    for node in group.nodes {
        let counted = match node.kind {
            Kind::Leaf(l) => l.shown,
            Kind::Group(_) => true,
            Kind::Status(_) => false,
        };
        if counted {
            if !node.label.is_empty() {
                out.push((
                    text_id_string(settings_id, group.name, node.field, "label"),
                    node.label,
                ));
            }
            if !node.help.is_empty() {
                out.push((
                    text_id_string(settings_id, group.name, node.field, "help"),
                    node.help,
                ));
            }
        }
        if let Kind::Group(c) = node.kind {
            out.extend(texts(settings_id, c));
        }
    }
    out
}

/// [`texts`] leaked for the process (a derived root keeps it in a `OnceLock`).
pub fn leak_texts(
    settings_id: &'static str,
    group: &'static Group,
) -> &'static [(&'static str, &'static str)] {
    let list: Vec<(&'static str, &'static str)> = texts(settings_id, group)
        .into_iter()
        .map(|(id, english)| (&*Box::leak(id.into_boxed_str()), english))
        .collect();
    Box::leak(list.into_boxed_slice())
}

/// One stored value found by [`slots`].
#[derive(Clone, Copy, Debug)]
pub struct Slot {
    /// Its record.
    pub record: u8,
    /// Its stored position.
    pub at: u16,
    /// The record's flag.
    pub flag: bool,
    /// Its static.
    pub param: &'static Param,
}

/// Every stored value of `group` and its nested groups, depth-first in
/// declaration order.
pub fn slots(group: &'static Group) -> Vec<Slot> {
    let mut out = Vec::new();
    for node in group.nodes {
        match node.kind {
            Kind::Leaf(l) => out.push(Slot {
                record: l.record,
                at: l.at,
                flag: l.flag,
                param: (l.param)(),
            }),
            Kind::Group(c) => out.extend(slots(c)),
            Kind::Status(_) => {}
        }
    }
    out
}

/// The per-save adapter of one record of a derived tree: a [`Params`] over
/// the tree's values (the flag field as Enabled, the others in ascending
/// `at`), built on first use. Derefs to that [`Params`].
pub struct Record {
    version: u8,
    record: u8,
    group: &'static Group,
    params: OnceLock<Params>,
}

impl Record {
    /// Record `record` of the tree rooted at `group`, at `version`.
    pub const fn new(version: u8, record: u8, group: &'static Group) -> Record {
        Record {
            version,
            record,
            group,
            params: OnceLock::new(),
        }
    }

    /// The [`Params`] (built once).
    pub fn get(&self) -> &Params {
        self.params.get_or_init(|| {
            let all: Vec<Slot> = slots(self.group)
                .into_iter()
                .filter(|s| s.record == self.record)
                .collect();
            let flag = all
                .iter()
                .find(|s| s.flag)
                .map(|s| s.param)
                .expect("derived settings: a record without a #[packed(flag)] field");
            let mut rest: Vec<Slot> = all.into_iter().filter(|s| !s.flag).collect();
            rest.sort_by_key(|s| s.at);
            let params: Vec<&'static Param> = rest.iter().map(|s| s.param).collect();
            Params::new(self.version, flag, Box::leak(params.into_boxed_slice()))
        })
    }
}

impl core::ops::Deref for Record {
    type Target = Params;
    fn deref(&self) -> &Params {
        self.get()
    }
}

impl Adapter for Record {
    fn version(&self) -> u8 {
        self.version
    }
    fn payload_bytes(&self) -> usize {
        self.get().payload_bytes()
    }
    fn layout_hash(&self) -> u32 {
        self.get().layout_hash()
    }
    fn capture(&self) -> Body {
        self.get().capture()
    }
    fn restore(&self, body: Option<&Body>) {
        self.get().restore(body)
    }
    fn new_game(&self) {
        self.get().new_game()
    }
    fn accepts_new_game_seed(&self) -> bool {
        true
    }
}

#[cfg(test)]
#[path = "derived_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "derived_global_tests.rs"]
mod global_tests;

#[cfg(test)]
#[path = "derived_scale_tests.rs"]
mod scale_tests;
