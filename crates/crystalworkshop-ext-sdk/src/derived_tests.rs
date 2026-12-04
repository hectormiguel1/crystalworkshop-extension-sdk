use super::*;
use crate::manifest::{self as m, ROLE_SETTING};
use crate::packed;
use crate::per_save;
use crate::settings::{Meta, SETTING_STATUS, controls, text};
use std::sync::{Mutex, MutexGuard};

fn serial() -> MutexGuard<'static, ()> {
    static LOCK: Mutex<()> = Mutex::new(());
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

static ON: Param = Param::flag("TreeOn", false);
static MODE: Param = Param::new("Mode", 0, 0, 2);
static LEVEL: Param = Param::new("Level", 5, 1, 9);
static HIDDEN: Param = Param::flag("HiddenBool", false);
static COUNT: Param = Param::new("Count", 10, 0, 100);

fn state() -> Cow<'static, str> {
    Cow::Borrowed("ok")
}
fn level_on() -> bool {
    ON.is_on()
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

const fn node(field: &'static str, label: &'static str, help: &'static str, kind: Kind) -> Node {
    Node {
        field,
        label,
        help,
        presentation: 0,
        kind,
    }
}

const DEEP: Group = Group {
    name: "Deep",
    nodes: &[
        node(
            "level",
            "Level",
            "Lvl",
            Kind::Leaf(Leaf {
                step: 2,
                display: Some(Display {
                    prefix: "",
                    suffix: "%",
                    decimals: 0,
                }),
                enabled_when: Some(level_on as fn() -> bool),
                ..leaf(|| &LEVEL, "Level", (5, 1, 9), 0)
            }),
        ),
        node(
            "hidden_bool",
            "",
            "",
            Kind::Leaf(Leaf {
                bool_kind: true,
                shown: false,
                ..leaf(|| &HIDDEN, "HiddenBool", (0, 0, 1), 1)
            }),
        ),
    ],
};
const GENERAL: Group = Group {
    name: "General",
    nodes: &[
        node(
            "tree_on",
            "On",
            "Turns it on",
            Kind::Leaf(Leaf {
                flag: true,
                bool_kind: true,
                switch: true,
                ..leaf(|| &ON, "TreeOn", (0, 0, 1), 0)
            }),
        ),
        node(
            "mode",
            "Mode",
            "",
            Kind::Leaf(Leaf {
                options: &["A", "B", "C"],
                ..leaf(|| &MODE, "Mode", (0, 0, 2), 2)
            }),
        ),
        node("deep", "Deep", "", Kind::Group(&DEEP)),
    ],
};
const NUMBERS: Group = Group {
    name: "Numbers",
    nodes: &[Node {
        presentation: abi::SETTING_ADVANCED,
        ..node(
            "count",
            "Count",
            "How many",
            Kind::Leaf(Leaf {
                step: 5,
                ..leaf(|| &COUNT, "Count", (10, 0, 100), 3)
            }),
        )
    }],
};
const TREE: Group = Group {
    name: "Tree",
    nodes: &[
        node(
            "state",
            "Status",
            "",
            Kind::Status(state as fn() -> Cow<'static, str>),
        ),
        node("general", "General", "General help", Kind::Group(&GENERAL)),
        Node {
            presentation: abi::SETTING_ADVANCED,
            ..node("numbers", "Numbers", "", Kind::Group(&NUMBERS))
        },
    ],
};
const ROOT: Root = Root {
    settings_id: "test-tree",
    unit: "example.tree",
    game: abi::GAME_XIII,
    records: &[RecordSpec {
        unit: "example.tree",
        version: 2,
        global: None,
    }],
    group: &TREE,
};
static RECORD: Record = Record::new(2, 0, ROOT.group);
static HAND: Params = Params::new(2, &ON, &[&LEVEL, &HIDDEN, &MODE, &COUNT]);

#[test]
fn derived_record_opts_in_to_new_game_seed() {
    assert!(per_save::Adapter::accepts_new_game_seed(&RECORD));
    assert!(!per_save::Adapter::accepts_new_game_seed(&HAND));
}

const LEN: usize = manifest_len(&ROOT);
const BYTES: [u8; LEN] = manifest::<LEN>(&ROOT);

fn id(owner: &str, field: &str, role: &str) -> String {
    text_id_string("test-tree", owner, field, role)
}

/// A leaked copy of `g` for trees built at run time (`check` cases).
fn leak(g: Group) -> &'static Group {
    Box::leak(Box::new(g))
}
fn root_of(group: &'static Group) -> Root {
    Root { group, ..ROOT }
}

#[test]
fn text_ids_are_md_and_the_low_48_bits_of_fnv1a_64() {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for b in b"test-tree\0Tree\0general\0label" {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    let got = id("Tree", "general", "label");
    assert_eq!(got, format!("$md{:012x}", h & 0xffff_ffff_ffff));
    assert_eq!(got.len(), 15);
    assert_eq!(ztr_key("Gil"), *b"$ms8b1998869903");
    assert_eq!(ztr_key("%").as_slice(), crate::texts::key("%").as_bytes());
    assert_ne!(
        id("Tree", "general", "label"),
        id("Tree", "general", "help")
    );
}

#[test]
fn the_record_orders_by_at_and_keeps_the_flag_apart() {
    let _g = serial();
    let keys: Vec<&str> = RECORD.fields().iter().map(|f| f.key).collect();
    assert_eq!(keys, ["Level", "HiddenBool", "Mode", "Count"]);
    assert_eq!(RECORD.enabled().key, "TreeOn");
    assert_eq!(Adapter::version(&RECORD), 2);
    assert_eq!(
        RECORD.layout_hash(),
        per_save::layout_hash(2, RECORD.fields())
    );
    assert_eq!(RECORD.layout_hash(), HAND.layout_hash());
    assert_eq!(
        RECORD.payload_bytes(),
        packed::packed_len(RECORD.fields()) - 1
    );
}

#[test]
fn the_record_captures_and_restores_like_hand_params() {
    let _g = serial();
    RECORD.defaults();
    LEVEL.set(7);
    MODE.set(2);
    ON.set(1);
    assert_eq!(RECORD.capture(), HAND.capture());
    let body = RECORD.capture();
    RECORD.defaults();
    RECORD.restore(Some(&body));
    assert_eq!((LEVEL.get(), MODE.get(), ON.is_on()), (7, 2, true));
    RECORD.defaults();
}

#[test]
fn rows_flatten_groups_into_sections() {
    let p = ROOT.rows(crate::settings::Builder::new()).finish(&Meta {
        id: "example.tree",
        name: "Tree",
        author: "",
        release: "",
        help: "",
        website: None,
    });
    let c = unsafe { controls(p) };
    let ids: Vec<&str> = c.iter().map(|ctrl| unsafe { text(ctrl.id) }).collect();
    assert_eq!(
        ids,
        [
            "state",
            "general",
            "tree_on",
            "mode",
            "general.deep",
            "level",
            "numbers",
            "count"
        ]
    );
    assert_eq!(c[0].kind, SETTING_STATUS);
    assert_eq!(unsafe { text(c[0].label) }, "Status");
    assert_eq!(unsafe { text(c[1].label) }, id("Tree", "general", "label"));
    assert_eq!(unsafe { text(c[1].help) }, id("Tree", "general", "help"));
    assert_eq!(
        unsafe { text(c[2].label) },
        id("General", "tree_on", "label")
    );
    assert_eq!(c[3].kind, abi::SETTING_COMBO);
    assert_eq!(c[3].option_count, 3);
    assert_eq!(unsafe { text(c[3].help) }, "");
    assert_eq!(c[4].kind, abi::SETTING_SECTION);
    assert_eq!(c[5].kind, abi::SETTING_INTEGER);
    assert_eq!(c[5].step, 2.0);
    assert_eq!((c[5].min, c[5].max), (1.0, 9.0));
    let mut ext_kinds = Vec::new();
    let mut ext = c[5].extensions;
    while let Some(e) = unsafe { ext.as_ref() } {
        ext_kinds.push(e.kind);
        ext = e.next;
    }
    assert!(ext_kinds.contains(&abi::SETTING_EXT_DISPLAY));
    assert!(ext_kinds.contains(&abi::SETTING_EXT_STATE));
    assert_eq!(c[6].kind, abi::SETTING_SECTION);
    assert!(!c[6].extensions.is_null());
    let pres = unsafe { &*(c[6].extensions as *const abi::SettingPresentationExtension) };
    assert_eq!(pres.header.kind, abi::SETTING_EXT_PRESENTATION);
    assert_eq!(pres.flags, abi::SETTING_ADVANCED);
    assert_eq!(c[7].step, 5.0);
}

#[test]
fn texts_list_every_label_and_help_once_in_row_order() {
    assert_eq!(
        texts("test-tree", &TREE),
        vec![
            (id("Tree", "general", "label"), "General"),
            (id("Tree", "general", "help"), "General help"),
            (id("General", "tree_on", "label"), "On"),
            (id("General", "tree_on", "help"), "Turns it on"),
            (id("General", "mode", "label"), "Mode"),
            (id("General", "deep", "label"), "Deep"),
            (id("Deep", "level", "label"), "Level"),
            (id("Deep", "level", "help"), "Lvl"),
            (id("Tree", "numbers", "label"), "Numbers"),
            (id("Numbers", "count", "label"), "Count"),
            (id("Numbers", "count", "help"), "How many"),
        ]
    );
    let leaked = leak_texts("test-tree", &TREE);
    assert_eq!(leaked.len(), 11);
    assert_eq!(leaked[0].0, texts("test-tree", &TREE)[0].0);
}

#[test]
fn the_manifest_round_trips_through_the_decoder() {
    assert_eq!(check(&ROOT), None);
    assert_eq!(BYTES.len(), LEN);
    assert_eq!(
        u32::from_le_bytes(BYTES[12..16].try_into().unwrap()) as usize,
        LEN
    );
    let list = m::parse_all(&BYTES).unwrap();
    assert_eq!(list.len(), 1);
    let x = &list[0];
    assert_eq!(x.game, 1);
    assert_eq!(x.scope, m::SCOPE_PER_SAVE);
    assert_eq!(x.settings_id, "test-tree");
    assert_eq!(x.unit, "example.tree");
    assert_eq!(x.records.len(), 1);
    let r = &x.records[0];
    assert_eq!(r.unit, "example.tree");
    assert_eq!(r.version, 2);
    assert_eq!(r.flag_role, ROLE_SETTING);
    assert!(!r.flag_default);
    assert_eq!(r.layout_hash, RECORD.layout_hash());
    let decoded: Vec<(&str, i64, i64, i64)> = r
        .fields
        .iter()
        .map(|f| (f.key.as_str(), f.default, f.min, f.max))
        .collect();
    let expected: Vec<(&str, i64, i64, i64)> = RECORD
        .fields()
        .iter()
        .map(|f| (f.key, f.default, f.min, f.max))
        .collect();
    assert_eq!(decoded, expected);
    let summary: Vec<(&str, u8, Option<u16>)> = x
        .nodes
        .iter()
        .map(|n| (n.field.as_str(), n.kind, n.parent))
        .collect();
    assert_eq!(
        summary,
        [
            ("general", m::KIND_GROUP, None),
            ("tree_on", m::KIND_CHECKBOX, Some(0)),
            ("mode", m::KIND_CHOICE, Some(0)),
            ("deep", m::KIND_GROUP, Some(0)),
            ("level", m::KIND_INTEGER, Some(3)),
            ("numbers", m::KIND_GROUP, None),
            ("count", m::KIND_INTEGER, Some(5)),
        ]
    );
    assert_eq!(x.nodes[0].switch, Some(1));
    assert_eq!(x.nodes[3].switch, None);
    assert_eq!(x.nodes[0].label, id("Tree", "general", "label"));
    assert_eq!(x.nodes[3].help, "");
    let tree_on = x.nodes[1].value.as_ref().unwrap();
    assert_eq!(tree_on.field, None);
    assert_eq!(tree_on.step, 1);
    let mode = x.nodes[2].value.as_ref().unwrap();
    assert_eq!(mode.field, Some(2));
    let expected_opts: Vec<String> = ["A", "B", "C"]
        .into_iter()
        .map(|o| String::from_utf8(ztr_key(o).to_vec()).unwrap())
        .collect();
    assert_eq!(mode.options, expected_opts);
    let level = x.nodes[4].value.as_ref().unwrap();
    assert_eq!(level.field, Some(0));
    assert_eq!(level.step, 2);
    assert_eq!(level.prefix, "");
    assert_eq!(
        level.suffix,
        String::from_utf8(ztr_key("%").to_vec()).unwrap()
    );
    assert_eq!(x.nodes[4].flags, m::FLAG_GATED);
    let count = x.nodes[6].value.as_ref().unwrap();
    assert_eq!(count.field, Some(3));
    assert_eq!(x.nodes[6].flags, m::FLAG_ADVANCED);
    assert_eq!(x.nodes[5].flags, m::FLAG_ADVANCED);
}

#[test]
fn a_derived_record_backs_a_per_save_store() {
    static STORE: per_save::PerSave = per_save::PerSave::new("example.tree", &RECORD);
    assert_eq!(STORE.region_id(), Some("example.tree.per_save".into()));
    assert_eq!(STORE.adapter().layout_hash(), HAND.layout_hash());
}

/// The `check` rule cases.
#[path = "derived_check_tests.rs"]
mod check_cases;
