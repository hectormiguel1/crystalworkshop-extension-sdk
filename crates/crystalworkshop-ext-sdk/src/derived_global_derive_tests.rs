//! `#[derive(Settings)]` with a global record: a hidden leaf, a signed leaf
//! through named consts and `enabled_when`.
#![allow(dead_code)]
use crate::Settings;
use crate::abi;
use crate::derived::{self, GlobalSpec};
use crate::manifest::{self, ENCODING_PACKED, GlobalRecord, ROLE_NONE, SCOPE_GLOBAL};
use crate::packed::{self, Field, Layout};
use crate::settings::{Builder, Meta, controls, text};
use std::sync::{Mutex, MutexGuard};

fn serial() -> MutexGuard<'static, ()> {
    static LOCK: Mutex<()> = Mutex::new(());
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

const REGION: &str = "example.derived-global";
const SCHEMA: u32 = 3;
const MIN_OFFSET: i32 = -30;
const MAX_OFFSET: i32 = 60;

fn offset_on() -> bool {
    DG_ENABLED.is_on()
}

#[derive(Settings)]
#[settings(id = "test-derived-global", unit = "example.derived-global", game = abi::GAME_XIII,
    record(global, params = DG_PARAMS, version = 1, region = REGION, schema = SCHEMA))]
pub struct DerivedGlobal {
    #[setting(label = "Camera")]
    pub camera: DgCamera,
}

#[derive(Settings)]
pub struct DgCamera {
    #[packed(at = 0, param = DG_ENABLED)]
    #[setting(label = "Enabled")]
    pub enabled: bool,
    #[packed(default = 0, min = MIN_OFFSET, max = MAX_OFFSET, at = 1, param = DG_OFFSET)]
    #[setting(label = "Offset", suffix = " deg", enabled_when = offset_on)]
    pub offset: i32,
    #[packed(default = 10100, max = 2147483647, at = 2, param = DG_THRESHOLD)]
    pub threshold: u32,
}

#[test]
fn the_derived_global_record_matches_its_spec() {
    assert_eq!(derived::check(&DerivedGlobal::ROOT), None);
    let spec = DerivedGlobal::ROOT.records[0];
    assert_eq!(
        (spec.unit, spec.version, spec.global),
        (REGION, 1, Some(GlobalSpec { schema: SCHEMA }))
    );
    assert_eq!(
        (DG_PARAMS.region(), DG_PARAMS.schema(), DG_PARAMS.version()),
        (REGION, SCHEMA, 1)
    );
    let fields = [
        Field::new("Enabled", 0, 0, 1),
        Field::new("Offset", 0, -30, 60),
        Field::new("Threshold", 10100, 0, 2147483647),
    ];
    assert_eq!(DG_PARAMS.fields(), &fields[..]);
    assert_eq!(
        DG_PARAMS.layout(),
        Layout {
            version: 1,
            schema: SCHEMA,
            fields: DG_PARAMS.fields(),
        }
    );
}

#[test]
fn signed_and_nonnegative_statics_keep_the_stored_bits() {
    assert_eq!(
        (
            DG_OFFSET.key,
            DG_OFFSET.default,
            DG_OFFSET.min,
            DG_OFFSET.max
        ),
        ("Offset", 30, 0, 90)
    );
    assert_eq!(
        (DG_THRESHOLD.default, DG_THRESHOLD.min, DG_THRESHOLD.max),
        (10100, 0, 2147483647)
    );
    assert_eq!(
        (DG_ENABLED.default, DG_ENABLED.min, DG_ENABLED.max),
        (0, 0, 1)
    );
    let _g = serial();
    DG_PARAMS.defaults();
    assert_eq!(
        packed::encode(&DG_PARAMS.layout(), &DG_PARAMS.values(), &[]),
        Some(vec![0x01, 0x3C, 0x74, 0x27, 0x00, 0x00])
    );
}

#[test]
fn the_manifest_says_global() {
    let list = manifest::parse_all(DerivedGlobal::MANIFEST).unwrap();
    let m = &list[0];
    assert_eq!(m.scope, SCOPE_GLOBAL);
    let r = &m.records[0];
    assert_eq!((r.unit.as_str(), r.flag_role), (REGION, ROLE_NONE));
    assert_eq!(
        r.global,
        Some(GlobalRecord {
            schema: SCHEMA,
            encoding: ENCODING_PACKED,
        })
    );
    assert_eq!(r.region_id(), Some(REGION.to_string()));
    let mins: Vec<i64> = r.fields.iter().map(|f| f.min).collect();
    assert_eq!(mins, [0, -30, 0]);
    assert_eq!(m.nodes.len(), 3);
    assert_eq!(m.nodes[2].flags, manifest::FLAG_GATED);
}

#[test]
fn the_signed_row_reads_and_writes_true_values() {
    let _g = serial();
    DG_PARAMS.defaults();
    let p = DerivedGlobal::controls(Builder::new()).finish(&Meta {
        id: "example.derived-global",
        name: "Derived global",
        author: "",
        release: "",
        help: "",
        website: None,
    });
    let c = unsafe { controls(p) };
    let ids: Vec<&str> = c.iter().map(|ctrl| unsafe { text(ctrl.id) }).collect();
    assert_eq!(ids, ["camera", "enabled", "offset"]);
    let offset = &c[2];
    assert_eq!(offset.kind, abi::SETTING_INTEGER);
    assert_eq!((offset.min, offset.max, offset.step), (-30.0, 60.0, 1.0));
    assert_eq!(unsafe { offset.read.unwrap()(offset.user) }, 0.0);
    unsafe { offset.write.unwrap()(offset.user, -12.0) };
    assert_eq!(DG_OFFSET.get(), 18);
    assert_eq!(DG_PARAMS.values(), vec![0, -12, 10100]);
    unsafe { offset.write.unwrap()(offset.user, 99.0) };
    assert_eq!(DG_PARAMS.values()[1], 60);
    DG_PARAMS.defaults();
}
