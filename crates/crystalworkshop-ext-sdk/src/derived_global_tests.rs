//! The global-record form: `bias`, `Global`, the signed integer row, the
//! scope-2 manifest and the global `check` rules; plus a byte pin that a
//! per-save manifest is unchanged.
use super::*;
use crate::manifest::{self as m, GlobalRecord};
use crate::packed::{self, Field, Layout};
use crate::per_save;
use crate::settings::{Meta, controls, text};
use std::sync::{Mutex, MutexGuard};

fn serial() -> MutexGuard<'static, ()> {
    static LOCK: Mutex<()> = Mutex::new(());
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

const MIN_OFFSET: i64 = -30;

static G_ENABLED: Param = Param::flag("Enabled", false);
static G_OFFSET: Param = Param::new("Offset", 30, 0, 90);
static G_THRESHOLD: Param = Param::new("Threshold", 10100, 0, 2147483647);
static P_ON: Param = Param::flag("On", false);
static P_LEVEL: Param = Param::new("Level", 5, 1, 9);

fn offset_on() -> bool {
    G_ENABLED.is_on()
}

const fn leaf(
    param: fn() -> &'static Param,
    key: &'static str,
    (default, min, max): (i64, i64, i64),
    at: u16,
) -> Leaf {
    Leaf {
        param,
        key,
        default,
        min,
        max,
        at,
        record: 0,
        flag: false,
        bool_kind: false,
        shown: true,
        step: 1,
        display: None,
        options: &[],
        enabled_when: None,
        state: None,
        switch: false,
    }
}

const fn node(field: &'static str, label: &'static str, kind: Kind) -> Node {
    Node {
        field,
        label,
        help: "",
        presentation: 0,
        kind,
    }
}

const CAMERA: Group = Group {
    name: "Camera",
    nodes: &[
        node(
            "enabled",
            "Enabled",
            Kind::Leaf(Leaf {
                bool_kind: true,
                ..leaf(|| &G_ENABLED, "Enabled", (0, 0, 1), 0)
            }),
        ),
        node(
            "offset",
            "Offset",
            Kind::Leaf(Leaf {
                display: Some(Display {
                    prefix: "",
                    suffix: " deg",
                    decimals: 0,
                }),
                enabled_when: Some(offset_on as fn() -> bool),
                ..leaf(|| &G_OFFSET, "Offset", (0, MIN_OFFSET, 60), 1)
            }),
        ),
        node(
            "threshold",
            "",
            Kind::Leaf(Leaf {
                shown: false,
                ..leaf(|| &G_THRESHOLD, "Threshold", (10100, 0, 2147483647), 2)
            }),
        ),
    ],
};
const GLOBAL_TREE: Group = Group {
    name: "GlobalTree",
    nodes: &[node("camera", "Camera", Kind::Group(&CAMERA))],
};
const G_ROOT: Root = Root {
    settings_id: "test-global",
    unit: "example.global",
    game: abi::GAME_XIII,
    records: &[RecordSpec {
        unit: "example.global",
        version: 1,
        global: Some(GlobalSpec { schema: 2 }),
    }],
    group: &GLOBAL_TREE,
};
static G_PARAMS: Global = Global::new(1, 0, G_ROOT.group, "example.global", 2);
const G_LEN: usize = manifest_len(&G_ROOT);
const G_BYTES: [u8; G_LEN] = manifest::<G_LEN>(&G_ROOT);

const PIN: Group = Group {
    name: "Pin",
    nodes: &[
        node(
            "on",
            "On",
            Kind::Leaf(Leaf {
                flag: true,
                bool_kind: true,
                ..leaf(|| &P_ON, "On", (0, 0, 1), 0)
            }),
        ),
        node(
            "level",
            "Level",
            Kind::Leaf(leaf(|| &P_LEVEL, "Level", (5, 1, 9), 0)),
        ),
    ],
};
const P_ROOT: Root = Root {
    settings_id: "pin-tree",
    unit: "example.pin",
    game: abi::GAME_XIII,
    records: &[RecordSpec {
        unit: "example.pin",
        version: 1,
        global: None,
    }],
    group: &PIN,
};
const P_LEN: usize = manifest_len(&P_ROOT);
const P_BYTES: [u8; P_LEN] = manifest::<P_LEN>(&P_ROOT);

fn s(text: &str) -> Vec<u8> {
    let mut v = (text.len() as u16).to_le_bytes().to_vec();
    v.extend(text.as_bytes());
    v
}

/// `u16 15` and the label text id of `field` in struct `owner`.
fn label_id(settings_id: &str, owner: &str, field: &str) -> Vec<u8> {
    let mut v = 15u16.to_le_bytes().to_vec();
    v.extend(text_id(settings_id, owner, field, "label"));
    v
}

/// A top-level value row with no help, affixes or options.
fn row(kind: u8, field: &str, label: Vec<u8>, field_index: u16) -> Vec<u8> {
    let mut v = m::NONE.to_le_bytes().to_vec();
    v.extend([kind, 0]);
    v.extend(s(field));
    v.extend(label);
    v.extend([0, 0, 0, 0, 0, 0, 0]);
    v.extend(1i64.to_le_bytes());
    v.push(0);
    v.extend(field_index.to_le_bytes());
    v.extend(0u16.to_le_bytes());
    v
}

/// The per-save manifest of `P_ROOT` in the S1 wire format, byte by byte.
fn expected_pin() -> Vec<u8> {
    let mut body = vec![1, m::SCOPE_PER_SAVE];
    body.extend(s("pin-tree"));
    body.extend(s("example.pin"));
    body.push(1);
    body.extend(s("example.pin"));
    body.extend([1, m::ROLE_SETTING, 0]);
    let hash = per_save::layout_hash(1, &[Field::new("Level", 5, 1, 9)]);
    body.extend(hash.to_le_bytes());
    body.extend(1u16.to_le_bytes());
    body.extend(s("Level"));
    for v in [5i64, 1, 9] {
        body.extend(v.to_le_bytes());
    }
    body.extend(2u16.to_le_bytes());
    let on = label_id("pin-tree", "Pin", "on");
    body.extend(row(m::KIND_CHECKBOX, "on", on, m::NONE));
    let level = label_id("pin-tree", "Pin", "level");
    body.extend(row(m::KIND_INTEGER, "level", level, 0));
    let mut v = m::MAGIC.to_vec();
    v.extend(m::FORMAT.to_le_bytes());
    v.extend([0, 0]);
    v.extend(((m::HEADER_BYTES + body.len()) as u32).to_le_bytes());
    v.extend(body);
    v
}

fn leak(g: Group) -> &'static Group {
    Box::leak(Box::new(g))
}

fn global_root(unit: &'static str, schema: u32) -> Root {
    Root {
        records: Box::leak(Box::new([RecordSpec {
            unit,
            version: 1,
            global: Some(GlobalSpec { schema }),
        }])),
        ..G_ROOT
    }
}

/// `root` with a group holding only `kind` as field `x`.
fn one_leaf(root: Root, kind: Kind) -> Root {
    let nodes: &'static [Node] = Box::leak(Box::new([node("x", "X", kind)]));
    Root {
        group: leak(Group { name: "T", nodes }),
        ..root
    }
}

#[test]
fn bias_shifts_only_negative_minimums() {
    assert_eq!(bias(-30), 30);
    assert_eq!(bias(0), 0);
    assert_eq!(bias(5), 0);
    assert_eq!(bias(i32::MIN as i64), 2147483648);
}

#[test]
fn a_nonnegative_leaf_static_is_todays_static() {
    const DEFAULT: u8 = 5;
    const MIN: u8 = 1;
    const MAX: u32 = u32::MAX;
    static TODAY: Param = Param::new("Level", DEFAULT as u32, MIN as u32, MAX);
    static BIASED: Param = Param::new(
        "Level",
        (DEFAULT as i64 + bias(MIN as i64)) as u32,
        (MIN as i64 + bias(MIN as i64)) as u32,
        (MAX as i64 + bias(MIN as i64)) as u32,
    );
    assert_eq!(
        (TODAY.default, TODAY.min, TODAY.max),
        (BIASED.default, BIASED.min, BIASED.max)
    );
    assert_eq!((BIASED.default, BIASED.min, BIASED.max), (5, 1, u32::MAX));
}

#[test]
fn the_global_adapter_lists_fields_in_stored_order() {
    let fields = G_PARAMS.fields();
    assert_eq!(
        fields,
        &[
            Field::new("Enabled", 0, 0, 1),
            Field::new("Offset", 0, -30, 60),
            Field::new("Threshold", 10100, 0, 2147483647),
        ]
    );
    assert_eq!(
        G_PARAMS.layout(),
        Layout {
            version: 1,
            schema: 2,
            fields,
        }
    );
    assert_eq!(
        (G_PARAMS.region(), G_PARAMS.schema(), G_PARAMS.version()),
        ("example.global", 2, 1)
    );
    let keys: Vec<&str> = G_PARAMS.params().iter().map(|p| p.key).collect();
    assert_eq!(keys, ["Enabled", "Offset", "Threshold"]);
}

#[test]
fn values_and_apply_move_through_the_bias() {
    let _g = serial();
    G_PARAMS.defaults();
    assert_eq!(G_OFFSET.get(), 30);
    assert_eq!(G_PARAMS.values(), vec![0, 0, 10100]);
    assert!(G_PARAMS.apply(&[1, -30, 2147483647]));
    assert_eq!(
        (G_ENABLED.get(), G_OFFSET.get(), G_THRESHOLD.get()),
        (1, 0, 2147483647)
    );
    assert_eq!(G_PARAMS.values(), vec![1, -30, 2147483647]);
    assert!(!G_PARAMS.apply(&[0, 61, 0]));
    assert!(!G_PARAMS.apply(&[0, 0]));
    assert_eq!(G_PARAMS.values(), vec![1, -30, 2147483647]);
    G_PARAMS.defaults();
    assert_eq!(G_PARAMS.values(), vec![0, 0, 10100]);
}

#[test]
fn global_values_encode_to_the_bytes_a_store_writes() {
    let _g = serial();
    G_PARAMS.defaults();
    assert_eq!(
        packed::encode(&G_PARAMS.layout(), &G_PARAMS.values(), &[]),
        Some(vec![0x01, 0x3C, 0x74, 0x27, 0x00, 0x00])
    );
    assert!(G_PARAMS.apply(&[1, -30, 2147483647]));
    assert_eq!(
        packed::encode(&G_PARAMS.layout(), &G_PARAMS.values(), &[]),
        Some(vec![0x01, 0x01, 0xFF, 0xFF, 0xFF, 0x7F])
    );
    G_PARAMS.defaults();
}

#[test]
fn a_signed_row_shows_and_edits_the_true_range() {
    let _g = serial();
    G_PARAMS.defaults();
    let p = G_ROOT.rows(crate::settings::Builder::new()).finish(&Meta {
        id: "example.global",
        name: "Global",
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
    assert_eq!(G_OFFSET.get(), 18);
    assert_eq!(unsafe { offset.read.unwrap()(offset.user) }, -12.0);
    unsafe { offset.write.unwrap()(offset.user, 99.0) };
    assert_eq!(G_OFFSET.get(), 90);
    G_PARAMS.defaults();
}

#[test]
fn a_global_manifest_has_scope_2_and_the_trailer() {
    assert_eq!(check(&G_ROOT), None);
    assert_eq!(G_BYTES[17], m::SCOPE_GLOBAL);
    let list = m::parse_all(&G_BYTES).unwrap();
    assert_eq!(list[0].scope, m::SCOPE_GLOBAL);
    let r = &list[0].records[0];
    assert_eq!(
        (r.unit.as_str(), r.version, r.flag_role, r.flag_default),
        ("example.global", 1, m::ROLE_NONE, false)
    );
    assert_eq!(
        r.global,
        Some(GlobalRecord {
            schema: 2,
            encoding: m::ENCODING_PACKED,
        })
    );
    assert_eq!(r.layout_hash, per_save::layout_hash(1, G_PARAMS.fields()));
    let fields: Vec<(&str, i64, i64, i64)> = r
        .fields
        .iter()
        .map(|f| (f.key.as_str(), f.default, f.min, f.max))
        .collect();
    assert_eq!(
        fields,
        [
            ("Enabled", 0, 0, 1),
            ("Offset", 0, -30, 60),
            ("Threshold", 10100, 0, 2147483647),
        ]
    );
    let summary: Vec<(&str, u8, u8)> = list[0]
        .nodes
        .iter()
        .map(|n| (n.field.as_str(), n.kind, n.flags))
        .collect();
    assert_eq!(
        summary,
        [
            ("camera", m::KIND_GROUP, 0),
            ("enabled", m::KIND_CHECKBOX, 0),
            ("offset", m::KIND_INTEGER, m::FLAG_GATED),
        ]
    );
    assert_eq!(list[0].nodes[2].value.as_ref().unwrap().field, Some(1));
}

#[test]
fn a_per_save_manifest_keeps_its_bytes() {
    assert_eq!(check(&P_ROOT), None);
    assert_eq!(P_BYTES.to_vec(), expected_pin());
    assert_eq!(P_BYTES[17], m::SCOPE_PER_SAVE);
    assert_eq!(m::parse_all(&P_BYTES).unwrap()[0].records[0].global, None);
}

#[test]
fn check_refuses_mixed_records() {
    let root = Root {
        records: &[
            RecordSpec {
                unit: "example.global",
                version: 1,
                global: Some(GlobalSpec { schema: 2 }),
            },
            RecordSpec {
                unit: "example.pin",
                version: 1,
                global: None,
            },
        ],
        ..G_ROOT
    };
    assert_eq!(check(&root), Some(error::MIXED));
}

#[test]
fn check_refuses_a_bad_global_region_or_schema() {
    let long: &'static str = Box::leak("a".repeat(65).into_boxed_str());
    let max: &'static str = Box::leak("a".repeat(64).into_boxed_str());
    assert_eq!(check(&global_root("bad id", 2)), Some(error::GLOBAL));
    assert_eq!(check(&global_root("", 2)), Some(error::GLOBAL));
    assert_eq!(check(&global_root(long, 2)), Some(error::GLOBAL));
    assert_eq!(
        check(&global_root("example.global", 0)),
        Some(error::GLOBAL)
    );
    assert_eq!(check(&global_root(max, 2)), None);
    assert_eq!(check(&global_root("A.b_c-9", 1)), None);
}

#[test]
fn check_refuses_a_flag_in_a_global_record() {
    let flag = Kind::Leaf(Leaf {
        flag: true,
        bool_kind: true,
        ..leaf(|| &G_ENABLED, "Enabled", (0, 0, 1), 0)
    });
    assert_eq!(check(&one_leaf(G_ROOT, flag)), Some(error::GLOBAL_FLAG));
}

#[test]
fn check_refuses_negative_minimums_outside_global_integer_fields() {
    let signed = |min: i64, max: i64| Kind::Leaf(leaf(|| &G_OFFSET, "Offset", (0, min, max), 0));
    assert_eq!(
        check(&one_leaf(P_ROOT, signed(-30, 60))),
        Some(error::RANGE)
    );
    let negative_bool = Kind::Leaf(Leaf {
        bool_kind: true,
        ..leaf(|| &G_ENABLED, "Enabled", (0, -1, 1), 0)
    });
    assert_eq!(check(&one_leaf(G_ROOT, negative_bool)), Some(error::RANGE));
    let negative_choice = Kind::Leaf(Leaf {
        options: &["A", "B"],
        ..leaf(|| &G_OFFSET, "Offset", (0, -1, 0), 0)
    });
    assert_eq!(
        check(&one_leaf(G_ROOT, negative_choice)),
        Some(error::RANGE)
    );
    assert_eq!(
        check(&one_leaf(G_ROOT, signed(i32::MIN as i64 - 1, 0))),
        Some(error::RANGE)
    );
    assert_eq!(
        check(&one_leaf(G_ROOT, signed(-1, i32::MAX as i64 + 1))),
        Some(error::RANGE)
    );
    assert_eq!(
        check(&one_leaf(G_ROOT, signed(i32::MIN as i64, i32::MAX as i64))),
        None
    );
    let hidden = Kind::Leaf(Leaf {
        shown: false,
        ..leaf(|| &G_OFFSET, "Offset", (0, -5, 5), 0)
    });
    assert_eq!(check(&one_leaf(G_ROOT, hidden)), None);
}
