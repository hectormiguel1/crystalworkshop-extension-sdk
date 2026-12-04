/// More than 8 records.
pub const RECORDS: &str = "Settings: more than 8 records";
/// A record's unit id is empty or longer than 55 bytes, or its version is over 63.
pub const RECORD: &str =
    "Settings: a record needs a unit id of 1..=55 bytes and a version of 0..=63";
/// The settings id is not 1..=64 bytes of a-z, 0-9 and -.
pub const ID: &str = "Settings: `id` must be 1..=64 bytes of a-z, 0-9 and -";
/// The root's unit id is empty or longer than 64 bytes.
pub const UNIT: &str = "Settings: `unit` must be 1..=64 bytes";
/// The game is not exactly one game.
pub const GAME: &str = "Settings: `game` must be GAME_XIII, GAME_XIII_2 or GAME_LR";
/// A row nested deeper than 8 levels (`manifest::MAX_DEPTH`; a top-level
/// row is level 1), which the manifest reader refuses.
pub const DEPTH: &str =
    "Settings: rows nested deeper than 8 levels (a top-level row is level 1; at most 7 groups)";
/// More than 256 rows.
pub const ROWS: &str = "Settings: more than 256 rows";
/// A field names a record the root does not declare.
pub const NO_RECORD: &str = "Settings: a field names a record the root does not declare";
/// A value or range is invalid. A negative `min` is allowed only on an
/// integer row or a hidden field of a global record, with
/// `i32::MIN <= min` and `max <= i32::MAX`.
pub const RANGE: &str = "Settings: every field needs 0 <= min <= default <= max <= u32::MAX";
/// A bool field stores something other than 0..=1.
pub const BOOL: &str = "Settings: bool fields store 0..=1";
/// A choice's options do not match its range.
pub const CHOICE: &str = "Settings: a choice needs one option per value from 0 (at most 256)";
/// Two stored keys are equal, ignoring ASCII case.
pub const DUPLICATE_KEY: &str = "Settings: duplicate packed key in the settings tree";
/// A record has no flag field, or more than one.
pub const FLAG: &str = "Settings: every record needs exactly one #[packed(flag)] bool field";
/// Two fields of one record have the same `at`.
pub const DUPLICATE_AT: &str = "Settings: duplicate #[packed(at)] in a record";
/// Two rows share a field name.
pub const DUPLICATE_ROW: &str = "Settings: duplicate row id (field name) in the settings tree";
/// A group's own row comes after one of its nested groups.
pub const ORDER: &str = "Settings: a group's own rows must come before its nested groups";
/// More than one switch in a group, or a switch that is not a shown bool.
pub const SWITCH: &str = "Settings: a group has at most one switch, a shown bool field";
/// A name, label, help, affix or option is too long, or decimals over 6.
pub const TEXT: &str = "Settings: field names <= 64, keys <= 255, labels and options <= 192, help <= 1024, affixes <= 24 bytes, decimals <= 6";
/// A shown integer row has step 0.
pub const STEP: &str = "Settings: step must be at least 1";
/// The manifest is larger than 64 KiB.
pub const SIZE: &str = "Settings: the manifest is larger than 64 KiB";
/// A tree has both per-save and global records.
pub const MIXED: &str = "Settings: a tree's records are all per save or all global";
/// A global record's region id is not 1..=64 bytes of ASCII letters,
/// digits, `.`, `_` and `-`, or its schema is 0.
pub const GLOBAL: &str =
    "Settings: a global record needs a region id (1..=64 of A-Z a-z 0-9 . _ -) and schema > 0";
/// A global record has a `#[packed(flag)]` field.
pub const GLOBAL_FLAG: &str = "Settings: a global record has no #[packed(flag)] field";
