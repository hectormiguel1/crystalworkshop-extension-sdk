//! Flat views of a settings tree for the const passes of `derived_encode.rs`
//! and `derived_check.rs`. The tree is walked once into fixed arrays and its
//! stored fields are sorted once, so no pass walks the whole tree again per
//! leaf, per field or per pair. A tree with more than [`CAP`] leaves (or, in
//! `derived_check.rs`, rows) does not fit: the callers then take their
//! original walks, which give the same answers.
use super::{Group, Kind, Leaf};

/// Leaves (and rows) the arrays hold.
pub(super) const CAP: usize = 512;

/// A tree's leaves and stored fields (built by [`flat`]).
pub(super) struct Flat {
    /// Every leaf, depth-first in declaration order (the order of
    /// `encode::leaf`); only the first `CAP` are kept.
    leaves: [Option<Leaf>; CAP],
    /// Leaves in the tree (also those past `CAP`).
    count: usize,
    /// One key per non-flag leaf, ascending:
    /// `record << 32 | at << 16 | leaf position`.
    keys: [u64; CAP],
    /// Entries of `keys`.
    fields: usize,
    /// Per leaf position: the field index of a non-flag leaf (how many
    /// non-flag leaves of its record have a smaller `at`).
    rank: [u16; CAP],
}

impl Flat {
    /// The tree has at most `CAP` leaves: every other item is valid.
    pub(super) const fn fits(&self) -> bool {
        self.count <= CAP
    }

    /// The field index of the leaf at depth-first position `pos` (`fits`).
    pub(super) const fn rank(&self, pos: usize) -> u16 {
        self.rank[pos]
    }
}

const fn collect(g: &Group, f: &mut Flat) {
    let mut i = 0;
    while i < g.nodes.len() {
        match g.nodes[i].kind {
            Kind::Leaf(l) => {
                if f.count < CAP {
                    f.leaves[f.count] = Some(l);
                }
                f.count += 1;
            }
            Kind::Group(c) => collect(c, f),
            Kind::Status(_) => {}
        }
        i += 1;
    }
}

/// `root`'s leaves, depth-first, and its non-flag leaves sorted by record,
/// `at` and position, with each one's field index.
pub(super) const fn flat(root: &Group) -> Flat {
    let mut f = Flat {
        leaves: [None; CAP],
        count: 0,
        keys: [0; CAP],
        fields: 0,
        rank: [0; CAP],
    };
    collect(root, &mut f);
    if !f.fits() {
        return f;
    }
    let mut k = 0;
    while k < f.count {
        if let Some(l) = f.leaves[k]
            && !l.flag
        {
            f.keys[f.fields] = ((l.record as u64) << 32) | ((l.at as u64) << 16) | k as u64;
            f.fields += 1;
        }
        k += 1;
    }
    sort(&mut f.keys, f.fields);
    let mut run = 0;
    let mut same_at = 0;
    let mut j = 0;
    while j < f.fields {
        let key = f.keys[j];
        if j == 0 || (key >> 32) != (f.keys[j - 1] >> 32) {
            run = j;
            same_at = j;
        } else if (key >> 16) != (f.keys[j - 1] >> 16) {
            same_at = j;
        }
        f.rank[(key & 0xffff) as usize] = (same_at - run) as u16;
        j += 1;
    }
    f
}

/// Sort `keys[..n]` ascending (heap sort, `n <= CAP`).
pub(super) const fn sort(keys: &mut [u64; CAP], n: usize) {
    let mut start = n / 2;
    while start > 0 {
        start -= 1;
        sift(keys, start, n);
    }
    let mut end = n;
    while end > 1 {
        end -= 1;
        keys.swap(0, end);
        sift(keys, 0, end);
    }
}

const fn sift(keys: &mut [u64; CAP], top: usize, end: usize) {
    let mut at = top;
    loop {
        let mut child = 2 * at + 1;
        if child >= end {
            return;
        }
        if child + 1 < end && keys[child] < keys[child + 1] {
            child += 1;
        }
        if keys[at] >= keys[child] {
            return;
        }
        keys.swap(at, child);
        at = child;
    }
}

/// Where `record`'s keys start (`f.fields` when no later record has keys).
pub(super) const fn run_start(f: &Flat, record: u8) -> usize {
    let mut j = 0;
    while j < f.fields && (f.keys[j] >> 32) < record as u64 {
        j += 1;
    }
    j
}

/// How many keys `record` has from `start` (its [`run_start`]).
pub(super) const fn run_len(f: &Flat, record: u8, start: usize) -> usize {
    let mut j = start;
    while j < f.fields && (f.keys[j] >> 32) == record as u64 {
        j += 1;
    }
    j - start
}

/// Field `k` of the record whose keys start at `start` (`k` below its
/// [`run_len`]): the first leaf, in declaration order, whose field index is
/// `k`; `None` when no field has index `k` (fields sharing an `at` share
/// one index).
pub(super) const fn field(f: &Flat, start: usize, k: usize) -> Option<Leaf> {
    let key = f.keys[start + k];
    if k == 0 || (f.keys[start + k - 1] >> 16) != (key >> 16) {
        f.leaves[(key & 0xffff) as usize]
    } else {
        None
    }
}

/// The first flag leaf of `record`, in declaration order (`f` fits).
pub(super) const fn flag(f: &Flat, record: u8) -> Option<Leaf> {
    let mut k = 0;
    while k < f.count {
        if let Some(l) = f.leaves[k]
            && l.flag
            && l.record == record
        {
            return Some(l);
        }
        k += 1;
    }
    None
}

/// Two non-flag leaves of `record` with the same `at` (`f` fits).
pub(super) const fn duplicate_at(f: &Flat, record: u8) -> bool {
    let mut j = 1;
    while j < f.fields {
        let key = f.keys[j];
        if (key >> 32) == record as u64 && (key >> 16) == (f.keys[j - 1] >> 16) {
            return true;
        }
        j += 1;
    }
    false
}

/// Two leaves whose keys are equal ignoring ASCII case (`f` fits).
pub(super) const fn duplicate_key(f: &Flat) -> bool {
    let mut names = [""; CAP];
    let mut k = 0;
    while k < f.count {
        if let Some(l) = f.leaves[k] {
            names[k] = l.key;
        }
        k += 1;
    }
    has_duplicate(&names, f.count, true)
}

/// FNV-1a 32 of `s`, ASCII-lowercased when `fold`.
const fn hash(s: &str, fold: bool) -> u32 {
    let b = s.as_bytes();
    let mut h = 0x811c_9dc5u32;
    let mut i = 0;
    while i < b.len() {
        let mut c = b[i];
        if fold {
            c = c.to_ascii_lowercase();
        }
        h = (h ^ c as u32).wrapping_mul(0x0100_0193);
        i += 1;
    }
    h
}

/// `a == b`, ignoring ASCII case when `fold`.
const fn equal(a: &str, b: &str, fold: bool) -> bool {
    if fold {
        return a.eq_ignore_ascii_case(b);
    }
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    let mut i = 0;
    while i < a.len() {
        if a[i] != b[i] {
            return false;
        }
        i += 1;
    }
    true
}

/// Two of `names[..n]` are equal (ignoring ASCII case when `fold`): the
/// names are sorted by hash once and compared only where hashes are equal.
pub(super) const fn has_duplicate(names: &[&str; CAP], n: usize, fold: bool) -> bool {
    let mut keys = [0u64; CAP];
    let mut k = 0;
    while k < n {
        keys[k] = ((hash(names[k], fold) as u64) << 16) | k as u64;
        k += 1;
    }
    sort(&mut keys, n);
    let mut start = 0;
    let mut j = 1;
    while j < n {
        if (keys[j] >> 16) != (keys[j - 1] >> 16) {
            start = j;
        } else {
            let right = names[(keys[j] & 0xffff) as usize];
            let mut i = start;
            while i < j {
                if equal(names[(keys[i] & 0xffff) as usize], right, fold) {
                    return true;
                }
                i += 1;
            }
        }
        j += 1;
    }
    false
}
