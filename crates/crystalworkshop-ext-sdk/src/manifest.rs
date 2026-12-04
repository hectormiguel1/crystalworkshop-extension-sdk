//! Settings manifests: the bytes `#[derive(Settings)]` puts in a unit DLL's
//! [`SECTION`] so a mod manager can show and edit the unit's stored settings
//! without loading the DLL ([`crate::derived`] builds them, [`parse_all`]
//! reads them). Every count and length is bounded; anything malformed is
//! refused, never guessed.
//!
//! Layout (little endian; `str` = u16 byte length + UTF-8 of at most
//! [`MAX_STR`] bytes, empty = none):
//!
//! ```text
//! blob    magic "CWSET\0\0\0" | u16 format (1) | u16 reserved (0) | u32 blob bytes (header included)
//!         u8 game (1 XIII, 2 XIII-2, 3 LR) | u8 scope (1 per save, 2 global, 3 in game only)
//!         str settings id | str unit id | u8 record count | records | u16 node count | nodes
//! record  str unit | u8 version | u8 flag role (0 none, 1 setting, 2 private) | u8 flag default
//!         | u32 layout hash | u16 field count | fields in stored order: str key | i64 default | i64 min | i64 max
//!         scope 2 only, after the fields: u32 region schema (> 0) | u8 encoding (1 packed)
//! node    u16 parent (0xFFFF: top level) | u8 kind | u8 flags | str field | str label id | str help id
//!         group (kind 0):  u16 switch node (0xFFFF: none)
//!         value (kind 1 checkbox, 2 integer, 3 choice): str prefix key | str suffix key | u8 decimals
//!         | i64 step | u8 record | u16 field (0xFFFF: the record's flag) | u16 option count | option keys
//! ```

use crate::packed::{self, Field, Layout};
use crate::per_save;
use crate::storage;
use std::sync::Mutex;

#[path = "manifest_decode.rs"]
mod decode;
pub use decode::{parse, parse_all};

/// The PE section a settings manifest lives in.
pub const SECTION: &str = ".cwset";
/// The first eight bytes of every manifest blob.
pub const MAGIC: [u8; 8] = *b"CWSET\0\0\0";
/// The manifest format this reader understands.
pub const FORMAT: u16 = 1;
/// Bytes before the body: magic, format, reserved, total length.
pub const HEADER_BYTES: usize = 16;
/// Largest blob accepted, header included.
pub const MAX_BYTES: usize = 65536;
/// Most records in one manifest.
pub const MAX_RECORDS: usize = 8;
/// Most nodes (groups and rows) in one manifest.
pub const MAX_NODES: usize = 256;
/// Deepest group nesting.
pub const MAX_DEPTH: usize = 8;
/// Most stored fields in one record.
pub const MAX_FIELDS: usize = 256;
/// Most options of one choice row.
pub const MAX_OPTIONS: usize = 256;
/// Longest string in the format, in bytes.
pub const MAX_STR: usize = 255;
/// The "none" value of a `u16` index (no parent, no switch, the record's flag).
pub const NONE: u16 = 0xFFFF;
/// Scope byte: one value per save.
pub const SCOPE_PER_SAVE: u8 = 1;
/// Scope byte: global records (one host region per record, the same for
/// every save).
pub const SCOPE_GLOBAL: u8 = 2;
/// Scope byte: in-game settings only (no records).
pub const SCOPE_IN_GAME: u8 = 3;
/// Node kind: a group (one in-game section).
pub const KIND_GROUP: u8 = 0;
/// Node kind: a checkbox row.
pub const KIND_CHECKBOX: u8 = 1;
/// Node kind: an integer row.
pub const KIND_INTEGER: u8 = 2;
/// Node kind: a choice row.
pub const KIND_CHOICE: u8 = 3;
/// Row flag: shown under the advanced toggle.
pub const FLAG_ADVANCED: u8 = 1;
/// Row flag: a collapsed group.
pub const FLAG_COLLAPSED: u8 = 2;
/// Row flag: changing it needs a restart.
pub const FLAG_RESTART: u8 = 4;
/// Row flag: experimental.
pub const FLAG_EXPERIMENTAL: u8 = 8;
/// Row flag: gated behind another setting.
pub const FLAG_GATED: u8 = 16;
/// Every row flag bit this reader knows.
pub const FLAGS_KNOWN: u8 = 31;
/// Record flag role: none.
pub const ROLE_NONE: u8 = 0;
/// Record flag role: a setting (its flag is Enabled).
pub const ROLE_SETTING: u8 = 1;
/// Record flag role: private to the unit.
pub const ROLE_PRIVATE: u8 = 2;
/// Global record encoding: the packed format of [`crate::packed`] (version
/// byte, packed fields, then a text tail kept as it is).
pub const ENCODING_PACKED: u8 = 1;

/// A decoded settings manifest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Manifest {
    /// The game byte (1 XIII, 2 XIII-2, 3 LR).
    pub game: u8,
    /// The scope byte (`SCOPE_PER_SAVE`, `SCOPE_GLOBAL` or `SCOPE_IN_GAME`).
    pub scope: u8,
    /// The settings tree's stable id.
    pub settings_id: String,
    /// The unit id.
    pub unit: String,
    /// The stored records, in index order.
    pub records: Vec<Record>,
    /// The groups and rows, in stored order.
    pub nodes: Vec<Node>,
}

/// One stored record of a manifest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    /// Per save: the unit id its region is named after (`<unit>.per_save`);
    /// global: the full region id.
    pub unit: String,
    /// The record version (byte 0 of the record).
    pub version: u8,
    /// The flag role (`ROLE_NONE`, `ROLE_SETTING` or `ROLE_PRIVATE`).
    pub flag_role: u8,
    /// The flag's default value.
    pub flag_default: bool,
    /// The layout hash of the fields at `version`.
    pub layout_hash: u32,
    /// The numeric fields, in stored order.
    pub fields: Vec<FieldSpec>,
    /// `Some` for a record of a [`SCOPE_GLOBAL`] manifest.
    pub global: Option<GlobalRecord>,
}

/// What a global record adds to a [`Record`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GlobalRecord {
    /// The host region schema the record is written with (above 0).
    pub schema: u32,
    /// How the region's bytes are encoded ([`ENCODING_PACKED`]).
    pub encoding: u8,
}

/// One numeric field of a stored record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FieldSpec {
    /// The stored key.
    pub key: String,
    /// Value of a fresh record.
    pub default: i64,
    /// Smallest value.
    pub min: i64,
    /// Largest value.
    pub max: i64,
}

/// One group or row of a manifest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Node {
    /// Index of the enclosing group (`None`: top level).
    pub parent: Option<u16>,
    /// `KIND_GROUP`, `KIND_CHECKBOX`, `KIND_INTEGER` or `KIND_CHOICE`.
    pub kind: u8,
    /// Row flags (`FLAG_*`).
    pub flags: u8,
    /// The field name (row id and section id segment).
    pub field: String,
    /// The label's text id (empty: none).
    pub label: String,
    /// The help's text id (empty: none).
    pub help: String,
    /// For a group: the node index of its switch checkbox.
    pub switch: Option<u16>,
    /// For a value row: what it shows and edits.
    pub value: Option<Value>,
}

/// What a value row shows and edits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Value {
    /// Prefix key (empty: none).
    pub prefix: String,
    /// Suffix key (empty: none).
    pub suffix: String,
    /// Decimal places, 0..=6.
    pub decimals: u8,
    /// Step of an integer row (at least 1).
    pub step: i64,
    /// Index of its record.
    pub record: u8,
    /// Index into the record's `fields`; `None`: the record's flag (Enabled).
    pub field: Option<u16>,
    /// Choice options (ZTR keys), one per value from 0.
    pub options: Vec<String>,
}

/// Why a manifest is refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// The bytes end before the blob says they should.
    Truncated,
    /// The blob does not start with `MAGIC`.
    Magic,
    /// The format number is not `FORMAT`.
    Format(u16),
    /// The reserved bytes are not zero.
    Reserved,
    /// The blob length is shorter than the header.
    Length,
    /// The blob is larger than `MAX_BYTES`.
    TooLarge,
    /// A count or string is over its limit.
    Limit,
    /// A string is not UTF-8.
    Utf8,
    /// The game byte is not 1, 2 or 3.
    Game(u8),
    /// The scope byte is unknown, or does not match the record count.
    Scope(u8),
    /// A row's kind is unknown.
    Kind(u8),
    /// A row has flag bits this reader does not know.
    Flags(u8),
    /// A row's parent is not an earlier group.
    Parent(u16),
    /// Groups are nested deeper than `MAX_DEPTH`.
    Depth,
    /// A row names a record that does not exist.
    Record(u8),
    /// A row names a field that does not exist.
    Field(u16),
    /// A group's switch is not a checkbox in that group.
    Switch(u16),
    /// Choice options do not match the field's range.
    Options,
    /// A value or range is invalid.
    Range,
    /// Two stored keys are equal, ignoring ASCII case.
    DuplicateKey,
    /// A record's layout hash does not match its fields.
    LayoutHash(u8),
    /// Bytes remain after the last row.
    Trailing,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let text: String = match self {
            Error::Truncated => "truncated".into(),
            Error::Magic => "not a settings manifest".into(),
            Error::Format(v) if *v > FORMAT => format!("format {v} (newer than this reader)"),
            Error::Format(v) => format!("format {v}"),
            Error::Reserved => "reserved bytes are not zero".into(),
            Error::Length => "bad length".into(),
            Error::TooLarge => "larger than 64 KiB".into(),
            Error::Limit => "a count or string is over its limit".into(),
            Error::Utf8 => "text is not UTF-8".into(),
            Error::Game(g) => format!("unknown game {g}"),
            Error::Scope(s) => format!("unknown or inconsistent scope {s}"),
            Error::Kind(k) => format!("unknown row kind {k}"),
            Error::Flags(x) => format!("unknown row flags {x:#04x}"),
            Error::Parent(p) => format!("row parent {p} is not an earlier group"),
            Error::Depth => "groups nested deeper than 8".into(),
            Error::Record(r) => format!("row names record {r}, which does not exist"),
            Error::Field(i) => format!("row names field {i}, which does not exist"),
            Error::Switch(s) => format!("group switch {s} is not a checkbox in that group"),
            Error::Options => "choice options do not match the field's range".into(),
            Error::Range => "a value or range is invalid".into(),
            Error::DuplicateKey => "duplicate stored key".into(),
            Error::LayoutHash(r) => format!("record {r}'s layout hash does not match its fields"),
            Error::Trailing => "bytes after the last row".into(),
        };
        write!(f, "settings manifest: {}", text)
    }
}

impl std::error::Error for Error {}

/// The layout hash of `fields` at `version`: the same value `per_save::layout_hash` gives for the packed fields.
pub fn layout_hash(version: u8, fields: &[FieldSpec]) -> u32 {
    let mut bytes = vec![version];
    for f in fields {
        bytes.extend(f.key.to_ascii_lowercase().bytes());
        bytes.push(0);
        bytes.extend(f.min.to_le_bytes());
        bytes.extend(f.max.to_le_bytes());
    }
    per_save::fnv1a(&bytes)
}

impl Record {
    /// The host region id of this record: the unit string itself for a
    /// global record, `<unit>.per_save` otherwise (`None` when invalid).
    pub fn region_id(&self) -> Option<String> {
        match self.global {
            Some(_) => storage::valid_id(&self.unit).then(|| self.unit.clone()),
            None => per_save::region_id(&self.unit),
        }
    }

    /// The packed layout (version = the record version; schema 1 per save, the region schema for a global record); field tables are built once per distinct table and kept for the process.
    pub fn layout(&self) -> Layout {
        static TABLES: Mutex<Vec<&'static [Field]>> = Mutex::new(Vec::new());
        let mut tables = TABLES.lock().unwrap_or_else(|e| e.into_inner());
        let same = |t: &&'static [Field]| {
            t.len() == self.fields.len()
                && t.iter().zip(&self.fields).all(|(a, b)| {
                    a.key == b.key && a.default == b.default && a.min == b.min && a.max == b.max
                })
        };
        let fields = match tables.iter().copied().find(same) {
            Some(t) => t,
            None => {
                let t: &'static [Field] = Box::leak(
                    self.fields
                        .iter()
                        .map(|f| {
                            Field::new(
                                Box::leak(f.key.clone().into_boxed_str()),
                                f.default,
                                f.min,
                                f.max,
                            )
                        })
                        .collect::<Vec<_>>()
                        .into_boxed_slice(),
                );
                tables.push(t);
                t
            }
        };
        Layout {
            version: self.version,
            schema: self.global.map_or(1, |g| g.schema),
            fields,
        }
    }

    /// Payload bytes of this per-save record: the packed fields, without the version byte.
    pub fn payload_bytes(&self) -> usize {
        packed::packed_len(self.layout().fields) - 1
    }

    /// Bytes this per-save record takes in its per-save region.
    pub fn record_bytes(&self) -> usize {
        per_save::record_bytes(self.payload_bytes())
    }

    /// The values of a global record's region `bytes` (packed fields, then
    /// a valid text tail); `None` for a per-save record, another encoding or
    /// bytes that do not decode.
    pub fn global_values(&self, bytes: &[u8]) -> Option<Vec<i64>> {
        let global = self.global?;
        if global.encoding != ENCODING_PACKED {
            return None;
        }
        packed::decode(&self.layout(), bytes).map(|(values, _)| values)
    }

    /// A global record's region bytes with `values` written over `old`: the
    /// packed fields re-encoded, every byte after them (the text tail) kept
    /// as it is. `None` when `old` does not decode ([`Record::global_values`])
    /// or a value is missing or out of range.
    pub fn global_bytes(&self, old: &[u8], values: &[i64]) -> Option<Vec<u8>> {
        self.global_values(old)?;
        let layout = self.layout();
        let mut bytes = packed::encode(&layout, values, &[])?;
        bytes.extend_from_slice(old.get(layout.packed_len()..)?);
        Some(bytes)
    }
}

impl Manifest {
    /// Nodes whose `parent` equals `parent`, with their index, in order.
    pub fn children(&self, parent: Option<u16>) -> Vec<(usize, &Node)> {
        self.nodes
            .iter()
            .enumerate()
            .filter(|(_, n)| n.parent == parent)
            .collect()
    }

    /// 1 for a top-level node, +1 per ancestor.
    pub fn depth(&self, index: usize) -> usize {
        let mut depth = 1;
        let mut up = self.nodes[index].parent;
        while let Some(p) = up {
            depth += 1;
            up = self.nodes[usize::from(p)].parent;
        }
        depth
    }
}

#[cfg(test)]
#[path = "manifest_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "manifest_global_tests.rs"]
mod global_tests;
