//! The const encoding half of `#[derive(Settings)]`: the manifest bytes
//! ([`manifest_len`], [`manifest`]) in the format [`crate::manifest`] reads.
//! The tree walks are shared with the validation in `derived_check.rs`.
//! `write` reads the stored fields from one `Flat` table
//! (`derived_table.rs`); the walks `field_index`, `field_count`, `field_at`
//! and `flag_of` serve a tree that does not fit it.
use super::table::{self, Flat};
use super::{Group, Kind, Leaf, Root, text_id, ztr_key};
use crate::abi;
use crate::manifest as m;
use crate::settings::SETTING_COLLAPSED;

struct W<const N: usize> {
    buf: [u8; N],
    at: usize,
}
impl<const N: usize> W<N> {
    const fn new() -> Self {
        W { buf: [0; N], at: 0 }
    }
    const fn u8(&mut self, v: u8) {
        if self.at < N {
            self.buf[self.at] = v;
        }
        self.at += 1;
    }
    const fn bytes(&mut self, b: &[u8]) {
        let mut i = 0;
        while i < b.len() {
            self.u8(b[i]);
            i += 1;
        }
    }
    const fn u16(&mut self, v: u16) {
        self.bytes(&v.to_le_bytes());
    }
    const fn u32(&mut self, v: u32) {
        self.bytes(&v.to_le_bytes());
    }
    const fn i64(&mut self, v: i64) {
        self.bytes(&v.to_le_bytes());
    }
    const fn str(&mut self, s: &str) {
        self.u16(s.len() as u16);
        self.bytes(s.as_bytes());
    }
    const fn id(&mut self, id: Option<[u8; 15]>) {
        match id {
            Some(b) => {
                self.u16(15);
                self.bytes(&b);
            }
            None => self.u16(0),
        }
    }
}

pub(super) const fn leaf_count(g: &Group) -> usize {
    let mut n = 0;
    let mut i = 0;
    while i < g.nodes.len() {
        match g.nodes[i].kind {
            Kind::Leaf(_) => n += 1,
            Kind::Group(c) => n += leaf_count(c),
            Kind::Status(_) => {}
        }
        i += 1;
    }
    n
}
pub(super) const fn leaf(g: &Group, k: usize) -> Option<(Leaf, &'static str)> {
    let mut k = k;
    let mut i = 0;
    while i < g.nodes.len() {
        match g.nodes[i].kind {
            Kind::Leaf(l) => {
                if k == 0 {
                    return Some((l, g.nodes[i].field));
                }
                k -= 1;
            }
            Kind::Group(c) => {
                let n = leaf_count(c);
                if k < n {
                    return leaf(c, k);
                }
                k -= n;
            }
            Kind::Status(_) => {}
        }
        i += 1;
    }
    None
}
pub(super) const fn node_count(g: &Group) -> usize {
    let mut n = 0;
    let mut i = 0;
    while i < g.nodes.len() {
        match g.nodes[i].kind {
            Kind::Leaf(l) => {
                if l.shown {
                    n += 1
                }
            }
            Kind::Group(c) => n += 1 + node_count(c),
            Kind::Status(_) => {}
        }
        i += 1;
    }
    n
}
pub(super) const fn field_index(root: &Group, record: u8, at: u16) -> u16 {
    let mut n = 0u16;
    let total = leaf_count(root);
    let mut k = 0;
    while k < total {
        if let Some((l, _)) = leaf(root, k)
            && !l.flag
            && l.record == record
            && l.at < at
        {
            n += 1;
        }
        k += 1;
    }
    n
}
pub(super) const fn field_count(root: &Group, record: u8) -> u16 {
    let mut n = 0u16;
    let total = leaf_count(root);
    let mut k = 0;
    while k < total {
        if let Some((l, _)) = leaf(root, k)
            && !l.flag
            && l.record == record
        {
            n += 1;
        }
        k += 1;
    }
    n
}
pub(super) const fn field_at(root: &Group, record: u8, k: u16) -> Option<Leaf> {
    let total = leaf_count(root);
    let mut i = 0;
    while i < total {
        if let Some((l, _)) = leaf(root, i)
            && !l.flag
            && l.record == record
            && field_index(root, record, l.at) == k
        {
            return Some(l);
        }
        i += 1;
    }
    None
}
pub(super) const fn flag_of(root: &Group, record: u8) -> Option<Leaf> {
    let total = leaf_count(root);
    let mut i = 0;
    while i < total {
        if let Some((l, _)) = leaf(root, i)
            && l.flag
            && l.record == record
        {
            return Some(l);
        }
        i += 1;
    }
    None
}
/// [`field_count`], read from `f` when it fits (`start`: the record's
/// `table::run_start`).
const fn count_in(f: &Flat, root: &Group, record: u8, start: usize) -> u16 {
    if f.fits() {
        table::run_len(f, record, start) as u16
    } else {
        field_count(root, record)
    }
}
/// [`field_at`], read from `f` when it fits.
const fn field_in(f: &Flat, root: &Group, record: u8, start: usize, k: u16) -> Option<Leaf> {
    if f.fits() {
        table::field(f, start, k as usize)
    } else {
        field_at(root, record, k)
    }
}
/// [`flag_of`], read from `f` when it fits.
const fn flag_in(f: &Flat, root: &Group, record: u8) -> Option<Leaf> {
    if f.fits() {
        table::flag(f, record)
    } else {
        flag_of(root, record)
    }
}
/// [`field_index`] of `l`, the leaf at depth-first position `pos`, read
/// from `f` when it fits.
const fn index_in(f: &Flat, root: &Group, pos: usize, l: Leaf) -> u16 {
    if f.fits() {
        f.rank(pos)
    } else {
        field_index(root, l.record, l.at)
    }
}

const fn fnv32(mut h: u32, b: &[u8]) -> u32 {
    let mut i = 0;
    while i < b.len() {
        h = (h ^ b[i] as u32).wrapping_mul(0x0100_0193);
        i += 1;
    }
    h
}
const fn layout_hash(f: &Flat, root: &Group, record: u8, start: usize, version: u8) -> u32 {
    let mut h = fnv32(0x811c_9dc5, &[version]);
    let n = count_in(f, root, record, start);
    let mut k = 0;
    while k < n {
        if let Some(l) = field_in(f, root, record, start, k) {
            let key = l.key.as_bytes();
            let mut i = 0;
            while i < key.len() {
                h = fnv32(h, &[key[i].to_ascii_lowercase()]);
                i += 1;
            }
            h = fnv32(h, &[0]);
            h = fnv32(h, &l.min.to_le_bytes());
            h = fnv32(h, &l.max.to_le_bytes());
        }
        k += 1;
    }
    h
}
const fn flags(presentation: u32, gated: bool) -> u8 {
    let mut f = 0;
    if presentation & abi::SETTING_ADVANCED != 0 {
        f |= m::FLAG_ADVANCED;
    }
    if presentation & SETTING_COLLAPSED != 0 {
        f |= m::FLAG_COLLAPSED;
    }
    if presentation & abi::SETTING_RESTART_REQUIRED != 0 {
        f |= m::FLAG_RESTART;
    }
    if presentation & abi::SETTING_EXPERIMENTAL != 0 {
        f |= m::FLAG_EXPERIMENTAL;
    }
    if gated {
        f |= m::FLAG_GATED;
    }
    f
}
const fn text(
    root: &Root,
    owner: &str,
    field: &str,
    role: &str,
    english: &str,
) -> Option<[u8; 15]> {
    if english.is_empty() {
        None
    } else {
        Some(text_id(root.settings_id, owner, field, role))
    }
}
const fn key_of(source: &str) -> Option<[u8; 15]> {
    if source.is_empty() {
        None
    } else {
        Some(ztr_key(source))
    }
}
const fn switch_of(g: &Group, me: u16) -> u16 {
    let mut shown = 0u16;
    let mut i = 0;
    while i < g.nodes.len() {
        if let Kind::Leaf(l) = g.nodes[i].kind
            && l.shown
        {
            if l.switch {
                return me + 1 + shown;
            }
            shown += 1;
        }
        i += 1;
    }
    m::NONE
}

/// `pos`: depth-first position of the next leaf (the index into `f`).
const fn write_nodes<const N: usize>(
    w: &mut W<N>,
    root: &Root,
    f: &Flat,
    g: &Group,
    parent: u16,
    next: &mut u16,
    pos: &mut usize,
) {
    let mut i = 0;
    while i < g.nodes.len() {
        let node = &g.nodes[i];
        match node.kind {
            Kind::Status(_) => {}
            Kind::Leaf(l) if !l.shown => {
                *pos += 1;
            }
            Kind::Leaf(l) => {
                w.u16(parent);
                w.u8(if !l.options.is_empty() {
                    m::KIND_CHOICE
                } else if l.bool_kind {
                    m::KIND_CHECKBOX
                } else {
                    m::KIND_INTEGER
                });
                w.u8(flags(
                    node.presentation,
                    l.enabled_when.is_some() || l.state.is_some(),
                ));
                w.str(node.field);
                w.id(text(root, g.name, node.field, "label", node.label));
                w.id(text(root, g.name, node.field, "help", node.help));
                match l.display {
                    Some(d) => {
                        w.id(key_of(d.prefix));
                        w.id(key_of(d.suffix));
                        w.u8(d.decimals);
                    }
                    None => {
                        w.id(None);
                        w.id(None);
                        w.u8(0);
                    }
                }
                w.i64(if l.bool_kind { 1 } else { l.step as i64 });
                w.u8(l.record);
                w.u16(if l.flag {
                    m::NONE
                } else {
                    index_in(f, root.group, *pos, l)
                });
                w.u16(l.options.len() as u16);
                let mut o = 0;
                while o < l.options.len() {
                    w.id(key_of(l.options[o]));
                    o += 1;
                }
                *next += 1;
                *pos += 1;
            }
            Kind::Group(c) => {
                let me = *next;
                w.u16(parent);
                w.u8(m::KIND_GROUP);
                w.u8(flags(node.presentation, false));
                w.str(node.field);
                w.id(text(root, g.name, node.field, "label", node.label));
                w.id(text(root, g.name, node.field, "help", node.help));
                w.u16(switch_of(c, me));
                *next += 1;
                write_nodes(w, root, f, c, me, next, pos);
            }
        }
        i += 1;
    }
}
const fn all_global(root: &Root) -> bool {
    let mut r = 0;
    while r < root.records.len() {
        if root.records[r].global.is_none() {
            return false;
        }
        r += 1;
    }
    true
}
const fn write<const N: usize>(w: &mut W<N>, root: &Root) {
    let flat = table::flat(root.group);
    w.bytes(&m::MAGIC);
    w.u16(m::FORMAT);
    w.u16(0);
    w.u32(N as u32);
    w.u8(root.game as u8);
    w.u8(if root.records.is_empty() {
        m::SCOPE_IN_GAME
    } else if all_global(root) {
        m::SCOPE_GLOBAL
    } else {
        m::SCOPE_PER_SAVE
    });
    w.str(root.settings_id);
    w.str(root.unit);
    w.u8(root.records.len() as u8);
    let mut r = 0;
    while r < root.records.len() {
        let spec = root.records[r];
        let record = r as u8;
        w.str(spec.unit);
        w.u8(spec.version);
        match flag_in(&flat, root.group, record) {
            Some(f) => {
                w.u8(if f.shown {
                    m::ROLE_SETTING
                } else {
                    m::ROLE_PRIVATE
                });
                w.u8(f.default as u8);
            }
            None => {
                w.u8(m::ROLE_NONE);
                w.u8(0);
            }
        }
        let start = table::run_start(&flat, record);
        w.u32(layout_hash(&flat, root.group, record, start, spec.version));
        let n = count_in(&flat, root.group, record, start);
        w.u16(n);
        let mut k = 0;
        while k < n {
            if let Some(l) = field_in(&flat, root.group, record, start, k) {
                w.str(l.key);
                w.i64(l.default);
                w.i64(l.min);
                w.i64(l.max);
            }
            k += 1;
        }
        if let Some(g) = spec.global {
            w.u32(g.schema);
            w.u8(m::ENCODING_PACKED);
        }
        r += 1;
    }
    w.u16(node_count(root.group) as u16);
    let mut next = 0u16;
    let mut pos = 0;
    write_nodes(w, root, &flat, root.group, m::NONE, &mut next, &mut pos);
}

/// Bytes of `root`'s manifest.
pub const fn manifest_len(root: &Root) -> usize {
    let mut w = W::<0>::new();
    write(&mut w, root);
    w.at
}

/// `root`'s manifest; `N` must be [`manifest_len`].
pub const fn manifest<const N: usize>(root: &Root) -> [u8; N] {
    let mut w = W::<N>::new();
    write(&mut w, root);
    assert!(w.at == N, "derived manifest: N is not manifest_len");
    w.buf
}
