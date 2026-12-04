//! The const validation half of `#[derive(Settings)]`: [`check`], the rules a
//! settings tree must keep. `#[derive(Settings)]` evaluates it at compile time.
//! Every rule visits the tree once; what is compared in pairs (keys, `at`s,
//! row names) is sorted once (`derived_table.rs`). A tree past `table::CAP`
//! leaves or rows takes the pairwise `slow_*` walks, which answer the same.
use super::encode::{leaf, leaf_count, manifest_len, node_count};
use super::table::{self, CAP};
use super::{Group, Kind, Leaf, Root, error};
use crate::abi;
use crate::manifest as m;

const fn row_count(g: &Group) -> usize {
    let mut n = 0;
    let mut i = 0;
    while i < g.nodes.len() {
        match g.nodes[i].kind {
            Kind::Leaf(l) => {
                if l.shown {
                    n += 1
                }
            }
            Kind::Status(_) => n += 1,
            Kind::Group(c) => n += 1 + row_count(c),
        }
        i += 1;
    }
    n
}
const fn row_name(g: &Group, k: usize) -> Option<&'static str> {
    let mut k = k;
    let mut i = 0;
    while i < g.nodes.len() {
        match g.nodes[i].kind {
            Kind::Leaf(l) => {
                if l.shown {
                    if k == 0 {
                        return Some(g.nodes[i].field);
                    }
                    k -= 1
                }
            }
            Kind::Status(_) => {
                if k == 0 {
                    return Some(g.nodes[i].field);
                }
                k -= 1
            }
            Kind::Group(c) => {
                if k == 0 {
                    return Some(g.nodes[i].field);
                }
                k -= 1;
                let n = row_count(c);
                if k < n {
                    return row_name(c, k);
                }
                k -= n;
            }
        }
        i += 1;
    }
    None
}
/// The level of the deepest node `g`'s manifest holds: a top-level row is
/// level 1, a group's rows one level below its own. Nodes are what
/// `encode::write_nodes` writes: shown fields and groups (a hidden field
/// or a status row is no node). The reader (`manifest_decode.rs`
/// `read_node`) refuses a node below `m::MAX_DEPTH`.
const fn node_depth(g: &Group) -> usize {
    let mut n = 0;
    let mut i = 0;
    while i < g.nodes.len() {
        let d = match g.nodes[i].kind {
            Kind::Leaf(l) => l.shown as usize,
            Kind::Status(_) => 0,
            Kind::Group(c) => 1 + node_depth(c),
        };
        if d > n {
            n = d;
        }
        i += 1;
    }
    n
}
const fn same(a: &str, b: &str) -> bool {
    let aa = a.as_bytes();
    let bb = b.as_bytes();
    if aa.len() != bb.len() {
        return false;
    }
    let mut i = 0;
    while i < aa.len() {
        if aa[i] != bb[i] {
            return false;
        }
        i += 1;
    }
    true
}
const fn order_ok(g: &Group) -> Option<&'static str> {
    let mut seen_group = false;
    let mut switches = 0;
    let mut i = 0;
    while i < g.nodes.len() {
        let node = &g.nodes[i];
        if node.field.len() > 64 || node.label.len() > 192 || node.help.len() > 1024 {
            return Some(error::TEXT);
        }
        match node.kind {
            Kind::Status(_) => {
                if seen_group {
                    return Some(error::ORDER);
                }
            }
            Kind::Leaf(l) => {
                if l.shown && seen_group {
                    return Some(error::ORDER);
                }
                if l.switch {
                    if !l.shown || !l.bool_kind {
                        return Some(error::SWITCH);
                    }
                    switches += 1;
                    if switches > 1 {
                        return Some(error::SWITCH);
                    }
                }
            }
            Kind::Group(c) => {
                seen_group = true;
                if let Some(reason) = order_ok(c) {
                    return Some(reason);
                }
            }
        }
        i += 1;
    }
    None
}

/// `storage::valid_id` as a const fn: 1..=64 bytes of ASCII letters,
/// digits, `.`, `_` and `-`.
const fn valid_region(id: &str) -> bool {
    let b = id.as_bytes();
    if b.is_empty() || b.len() > abi::STATE_MAX_ID {
        return false;
    }
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if !(c.is_ascii_alphanumeric() || c == b'.' || c == b'_' || c == b'-') {
            return false;
        }
        i += 1;
    }
    true
}

/// The first per-field rule `l` breaks, in the order [`check`] tests them.
const fn leaf_rule(root: &Root, l: &Leaf) -> Option<&'static str> {
    if l.record as usize >= root.records.len() {
        return Some(error::NO_RECORD);
    }
    if l.min > l.default || l.default > l.max {
        return Some(error::RANGE);
    }
    if l.min < 0 {
        let global = root.records[l.record as usize].global.is_some();
        if !global
            || l.bool_kind
            || !l.options.is_empty()
            || l.min < i32::MIN as i64
            || l.max > i32::MAX as i64
        {
            return Some(error::RANGE);
        }
    } else if l.max > u32::MAX as i64 {
        return Some(error::RANGE);
    }
    if l.bool_kind && (l.min != 0 || l.max != 1) {
        return Some(error::BOOL);
    }
    if !l.options.is_empty()
        && (l.min != 0
            || l.max + 1 != l.options.len() as i64
            || l.options.len() > m::MAX_OPTIONS
            || l.bool_kind)
    {
        return Some(error::CHOICE);
    }
    if l.key.is_empty() || l.key.len() > 255 {
        return Some(error::TEXT);
    }
    if let Some(d) = l.display
        && (d.prefix.len() > 24 || d.suffix.len() > 24 || d.decimals > 6)
    {
        return Some(error::TEXT);
    }
    let mut o = 0;
    while o < l.options.len() {
        if l.options[o].len() > 192 {
            return Some(error::TEXT);
        }
        o += 1;
    }
    if l.shown && !l.bool_kind && l.options.is_empty() && l.step == 0 {
        return Some(error::STEP);
    }
    None
}

/// The first rule a leaf of `g` breaks, leaves taken depth-first in
/// declaration order (the order of `encode::leaf`).
const fn leaf_rules(root: &Root, g: &Group) -> Option<&'static str> {
    let mut i = 0;
    while i < g.nodes.len() {
        match g.nodes[i].kind {
            Kind::Leaf(l) => {
                if let Some(reason) = leaf_rule(root, &l) {
                    return Some(reason);
                }
            }
            Kind::Group(c) => {
                if let Some(reason) = leaf_rules(root, c) {
                    return Some(reason);
                }
            }
            Kind::Status(_) => {}
        }
        i += 1;
    }
    None
}

/// The first flag rule a flag leaf of `record` in `g` breaks (depth-first);
/// `found` counts the record's flag leaves.
const fn flag_rules(
    g: &Group,
    record: u8,
    global: bool,
    found: &mut usize,
) -> Option<&'static str> {
    let mut i = 0;
    while i < g.nodes.len() {
        match g.nodes[i].kind {
            Kind::Leaf(l) => {
                if l.flag && l.record == record {
                    if global {
                        return Some(error::GLOBAL_FLAG);
                    }
                    *found += 1;
                    if !l.bool_kind {
                        return Some(error::FLAG);
                    }
                }
            }
            Kind::Group(c) => {
                if let Some(reason) = flag_rules(c, record, global, found) {
                    return Some(reason);
                }
            }
            Kind::Status(_) => {}
        }
        i += 1;
    }
    None
}

/// Two leaves of `g` whose keys are equal ignoring ASCII case, compared in
/// pairs (for a tree that does not fit the table).
pub(super) const fn slow_duplicate_key(g: &Group) -> bool {
    let total = leaf_count(g);
    let mut a = 0;
    while a < total {
        let mut b = a + 1;
        while b < total {
            if let (Some((left, _)), Some((right, _))) = (leaf(g, a), leaf(g, b))
                && left.key.eq_ignore_ascii_case(right.key)
            {
                return true;
            }
            b += 1;
        }
        a += 1;
    }
    false
}

/// Two non-flag leaves of `record` in `g` with the same `at`, compared in
/// pairs (for a tree that does not fit the table).
pub(super) const fn slow_duplicate_at(g: &Group, record: u8) -> bool {
    let total = leaf_count(g);
    let mut i = 0;
    while i < total {
        if let Some((left, _)) = leaf(g, i)
            && !left.flag
            && left.record == record
        {
            let mut j = i + 1;
            while j < total {
                if let Some((right, _)) = leaf(g, j)
                    && !right.flag
                    && right.record == record
                    && left.at == right.at
                {
                    return true;
                }
                j += 1;
            }
        }
        i += 1;
    }
    false
}

/// Two rows of `g` with the same field name, compared in pairs (for a tree
/// with more than `CAP` rows).
pub(super) const fn slow_duplicate_row(g: &Group) -> bool {
    let rows = row_count(g);
    let mut i = 0;
    while i < rows {
        if let Some(left) = row_name(g, i) {
            let mut j = i + 1;
            while j < rows {
                if let Some(right) = row_name(g, j)
                    && same(left, right)
                {
                    return true;
                }
                j += 1;
            }
        }
        i += 1;
    }
    false
}

/// The row names of `g` into `names` (the first `CAP`); `n` counts every
/// row.
const fn rows_into(g: &Group, names: &mut [&'static str; CAP], n: &mut usize) {
    let mut i = 0;
    while i < g.nodes.len() {
        let node = &g.nodes[i];
        let row = match node.kind {
            Kind::Leaf(l) => l.shown,
            Kind::Status(_) | Kind::Group(_) => true,
        };
        if row {
            if *n < CAP {
                names[*n] = node.field;
            }
            *n += 1;
        }
        if let Kind::Group(c) = node.kind {
            rows_into(c, names, n);
        }
        i += 1;
    }
}

/// Two rows of `g` with the same field name.
pub(super) const fn duplicate_row(g: &Group) -> bool {
    let mut names = [""; CAP];
    let mut n = 0;
    rows_into(g, &mut names, &mut n);
    if n > CAP {
        slow_duplicate_row(g)
    } else {
        table::has_duplicate(&names, n, false)
    }
}

/// The first rule `root` breaks, as one of [`super::error`]'s messages;
/// `None` for a valid tree. `#[derive(Settings)]` evaluates it at compile time
/// and fails the build with the message.
pub const fn check(root: &Root) -> Option<&'static str> {
    if root.records.len() > m::MAX_RECORDS {
        return Some(error::RECORDS);
    }
    let mut globals = 0;
    let mut r = 0;
    while r < root.records.len() {
        let spec = root.records[r];
        match spec.global {
            Some(g) => {
                globals += 1;
                if spec.version > 63 {
                    return Some(error::RECORD);
                }
                if !valid_region(spec.unit) || g.schema == 0 {
                    return Some(error::GLOBAL);
                }
            }
            None => {
                if spec.unit.is_empty() || spec.unit.len() > 55 || spec.version > 63 {
                    return Some(error::RECORD);
                }
            }
        }
        r += 1;
    }
    if globals != 0 && globals != root.records.len() {
        return Some(error::MIXED);
    }
    if root.settings_id.is_empty() || root.settings_id.len() > 64 {
        return Some(error::ID);
    }
    let id = root.settings_id.as_bytes();
    let mut i = 0;
    while i < id.len() {
        let c = id[i];
        if !((c >= b'a' && c <= b'z') || (c >= b'0' && c <= b'9') || c == b'-') {
            return Some(error::ID);
        }
        i += 1;
    }
    if root.unit.is_empty() || root.unit.len() > 64 {
        return Some(error::UNIT);
    }
    if root.game != abi::GAME_XIII && root.game != abi::GAME_XIII_2 && root.game != abi::GAME_LR {
        return Some(error::GAME);
    }
    if node_depth(root.group) > m::MAX_DEPTH {
        return Some(error::DEPTH);
    }
    if node_count(root.group) > m::MAX_NODES {
        return Some(error::ROWS);
    }
    if let Some(reason) = leaf_rules(root, root.group) {
        return Some(reason);
    }
    let flat = table::flat(root.group);
    let duplicate_key = if flat.fits() {
        table::duplicate_key(&flat)
    } else {
        slow_duplicate_key(root.group)
    };
    if duplicate_key {
        return Some(error::DUPLICATE_KEY);
    }
    let mut record = 0u8;
    while (record as usize) < root.records.len() {
        let global = root.records[record as usize].global.is_some();
        let mut flags_found = 0;
        if let Some(reason) = flag_rules(root.group, record, global, &mut flags_found) {
            return Some(reason);
        }
        if !global && flags_found != 1 {
            return Some(error::FLAG);
        }
        let duplicate_at = if flat.fits() {
            table::duplicate_at(&flat, record)
        } else {
            slow_duplicate_at(root.group, record)
        };
        if duplicate_at {
            return Some(error::DUPLICATE_AT);
        }
        record += 1;
    }
    if duplicate_row(root.group) {
        return Some(error::DUPLICATE_ROW);
    }
    if let Some(reason) = order_ok(root.group) {
        return Some(reason);
    }
    if manifest_len(root) > m::MAX_BYTES {
        return Some(error::SIZE);
    }
    None
}
