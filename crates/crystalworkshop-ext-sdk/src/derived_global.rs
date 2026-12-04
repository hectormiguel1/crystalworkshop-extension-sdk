//! The global-record adapter of `#[derive(Settings)]` ([`Global`]): one host
//! region per record, the same for every save. The unit's own store reads
//! and writes the region; this type lists the record's params and fields and
//! moves values between the params and the packed layout.
use super::encode::{leaf, leaf_count};
use super::{Group, Leaf, bias};
use crate::packed::{Field, Layout};
use crate::param::Param;
use std::sync::OnceLock;

/// One global record of a derived tree: its fields in ascending `at` (a
/// global record has no flag), built on first use. Values are the stored
/// values: a field with a negative `min` reads `param.get() - bias(min)`.
pub struct Global {
    version: u8,
    record: u8,
    group: &'static Group,
    region: &'static str,
    schema: u32,
    built: OnceLock<Built>,
}

struct Built {
    params: &'static [&'static Param],
    fields: &'static [Field],
}

impl Global {
    /// Record `record` of the tree rooted at `group`: packed format byte
    /// `version`, host region `region`, region schema `schema`.
    pub const fn new(
        version: u8,
        record: u8,
        group: &'static Group,
        region: &'static str,
        schema: u32,
    ) -> Global {
        Global {
            version,
            record,
            group,
            region,
            schema,
            built: OnceLock::new(),
        }
    }

    fn built(&self) -> &Built {
        self.built.get_or_init(|| {
            let mut leaves: Vec<Leaf> = (0..leaf_count(self.group))
                .filter_map(|k| leaf(self.group, k))
                .map(|(l, _)| l)
                .filter(|l| l.record == self.record && !l.flag)
                .collect();
            leaves.sort_by_key(|l| l.at);
            let params: Vec<&'static Param> = leaves.iter().map(|l| (l.param)()).collect();
            let fields: Vec<Field> = leaves
                .iter()
                .map(|l| Field::new(l.key, l.default, l.min, l.max))
                .collect();
            Built {
                params: Box::leak(params.into_boxed_slice()),
                fields: Box::leak(fields.into_boxed_slice()),
            }
        })
    }

    /// The host region id.
    pub fn region(&self) -> &'static str {
        self.region
    }

    /// The region schema.
    pub fn schema(&self) -> u32 {
        self.schema
    }

    /// The packed format byte (byte 0 of the region).
    pub fn version(&self) -> u8 {
        self.version
    }

    /// The record's params, in stored order.
    pub fn params(&self) -> &'static [&'static Param] {
        self.built().params
    }

    /// The packed fields, in stored order, with their true (signed) ranges.
    pub fn fields(&self) -> &'static [Field] {
        self.built().fields
    }

    /// The packed layout: [`Global::version`], [`Global::schema`] and
    /// [`Global::fields`].
    pub fn layout(&self) -> Layout {
        Layout {
            version: self.version,
            schema: self.schema,
            fields: self.fields(),
        }
    }

    /// The current values, one per field (`param.get() - bias(min)`).
    pub fn values(&self) -> Vec<i64> {
        let b = self.built();
        b.params
            .iter()
            .zip(b.fields)
            .map(|(p, f)| i64::from(p.get()) - bias(f.min))
            .collect()
    }

    /// Set every param from `values` (one per field, each in its field's
    /// range; change callbacks run): `true`. Anything else: `false`, and no
    /// param is set.
    pub fn apply(&self, values: &[i64]) -> bool {
        let b = self.built();
        if values.len() != b.fields.len() || values.iter().zip(b.fields).any(|(v, f)| !f.admits(*v))
        {
            return false;
        }
        for ((p, f), v) in b.params.iter().zip(b.fields).zip(values) {
            p.set((v + bias(f.min)) as u32);
        }
        true
    }

    /// Every param back to its default.
    pub fn defaults(&self) {
        for p in self.built().params {
            p.reset();
        }
    }
}
