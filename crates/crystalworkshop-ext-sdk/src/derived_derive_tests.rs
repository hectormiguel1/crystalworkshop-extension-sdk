//! `#[derive(Settings)]` against a hand-written tree of the same shape.
#![allow(dead_code)]
use crate::Settings;
use crate::abi;
use crate::derived::{self, Display, Group, Kind, Leaf, Node, RecordSpec, Root, Status};
use crate::manifest;
use crate::param::Param;
use crate::per_save::{self, Adapter};
use crate::settings::{Builder, Meta, controls, text};
use std::borrow::Cow;

fn state() -> Cow<'static, str> {
    Cow::Borrowed("ok")
}
fn level_on() -> bool {
    TREE_ON.is_on()
}
const ADVANCED: u32 = abi::SETTING_ADVANCED;

#[derive(Settings)]
#[settings(id = "test-tree", unit = "example.tree", game = abi::GAME_XIII,
    record(params = TREE_PARAMS, store = TREE_STORE, version = 2))]
pub struct Tree {
    #[setting(status = state, label = "Status")]
    pub state: Status,
    #[setting(label = "General", help = "General help")]
    pub general: General,
    #[setting(label = "Numbers", presentation = ADVANCED)]
    pub numbers: Numbers,
}

#[derive(Settings)]
pub struct General {
    #[packed(flag, key = "TreeOn")]
    #[setting(label = "On", help = "Turns it on", switch)]
    pub tree_on: bool,
    #[packed(max = 2, at = 2)]
    #[setting(label = "Mode", option = "A", option = "B", option = "C")]
    pub mode: u8,
    #[setting(label = "Deep")]
    pub deep: Deep,
}

#[derive(Settings)]
pub struct Deep {
    #[packed(default = 5, min = 1, max = 9, at = 0)]
    #[setting(label = "Level", help = "Lvl", step = 2, suffix = "%", enabled_when = level_on)]
    pub level: u32,
    #[packed(at = 1)]
    pub hidden_bool: bool,
}

#[derive(Settings)]
pub struct Numbers {
    #[packed(default = 10, max = 100, at = 3)]
    #[setting(label = "Count", help = "How many", step = 5, presentation = ADVANCED)]
    pub count: u32,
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
const H_DEEP: Group = Group {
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
                ..leaf(|| &HIDDEN_BOOL, "HiddenBool", (0, 0, 1), 1)
            }),
        ),
    ],
};
const H_GENERAL: Group = Group {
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
                ..leaf(|| &TREE_ON, "TreeOn", (0, 0, 1), 0)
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
        node("deep", "Deep", "", Kind::Group(&H_DEEP)),
    ],
};
const H_NUMBERS: Group = Group {
    name: "Numbers",
    nodes: &[Node {
        presentation: ADVANCED,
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
const H_TREE: Group = Group {
    name: "Tree",
    nodes: &[
        node(
            "state",
            "Status",
            "",
            Kind::Status(state as fn() -> Cow<'static, str>),
        ),
        node(
            "general",
            "General",
            "General help",
            Kind::Group(&H_GENERAL),
        ),
        Node {
            presentation: ADVANCED,
            ..node("numbers", "Numbers", "", Kind::Group(&H_NUMBERS))
        },
    ],
};
const H_ROOT: Root = Root {
    settings_id: "test-tree",
    unit: "example.tree",
    game: abi::GAME_XIII,
    records: &[RecordSpec {
        unit: "example.tree",
        version: 2,
        global: None,
    }],
    group: &H_TREE,
};
const H_LEN: usize = derived::manifest_len(&H_ROOT);
const H_BYTES: [u8; H_LEN] = derived::manifest::<H_LEN>(&H_ROOT);

#[test]
fn the_derived_manifest_is_byte_identical_to_the_hand_tree() {
    assert_eq!(Tree::MANIFEST, &H_BYTES[..]);
    assert_eq!(derived::check(&Tree::ROOT), None);
    assert_eq!(manifest::parse_all(Tree::MANIFEST).unwrap().len(), 1);
}

#[test]
fn the_derived_statics_and_record_match() {
    assert_eq!(
        (LEVEL.key, LEVEL.default, LEVEL.min, LEVEL.max),
        ("Level", 5, 1, 9)
    );
    assert_eq!((MODE.key, MODE.max), ("Mode", 2));
    assert_eq!((COUNT.default, COUNT.max), (10, 100));
    assert_eq!((TREE_ON.key, TREE_ON.default), ("TreeOn", 0));
    assert_eq!(HIDDEN_BOOL.key, "HiddenBool");
    let keys: Vec<&str> = TREE_PARAMS.fields().iter().map(|f| f.key).collect();
    assert_eq!(keys, ["Level", "HiddenBool", "Mode", "Count"]);
    assert_eq!(TREE_PARAMS.enabled().key, "TreeOn");
    assert_eq!(
        TREE_PARAMS.layout_hash(),
        per_save::layout_hash(2, TREE_PARAMS.fields())
    );
    assert_eq!(TREE_STORE.region_id(), Some("example.tree.per_save".into()));
}

#[test]
fn the_derived_rows_and_texts_match_the_hand_tree() {
    let meta = Meta {
        id: "example.tree",
        name: "Tree",
        author: "",
        release: "",
        help: "",
        website: None,
    };
    let p = Tree::controls(Builder::new()).finish(&meta);
    let q = H_ROOT.rows(Builder::new()).finish(&meta);
    let pc = unsafe { controls(p) };
    let qc = unsafe { controls(q) };
    assert_eq!(pc.len(), 8);
    assert_eq!(pc.len(), qc.len());
    for (a, b) in pc.iter().zip(qc.iter()) {
        assert_eq!(unsafe { text(a.id) }, unsafe { text(b.id) });
        assert_eq!(unsafe { text(a.label) }, unsafe { text(b.label) });
        assert_eq!(unsafe { text(a.help) }, unsafe { text(b.help) });
        assert_eq!(a.kind, b.kind);
        assert_eq!(a.min, b.min);
        assert_eq!(a.max, b.max);
        assert_eq!(a.step, b.step);
    }
    let derived_texts: Vec<(String, &str)> = Tree::texts()
        .iter()
        .map(|(id, english)| ((*id).to_string(), *english))
        .collect();
    let hand_texts = derived::texts("test-tree", &H_TREE);
    assert_eq!(derived_texts.len(), hand_texts.len());
    assert_eq!(derived_texts, hand_texts);
}

fn raw_gate() -> u32 {
    match RAW_MODE.get() {
        0 => 0,
        1 => abi::SETTING_VISIBLE,
        _ => abi::SETTING_VISIBLE | abi::SETTING_ENABLED,
    }
}

#[derive(Settings)]
#[settings(id = "raw-state", unit = "example.raw_state", game = abi::GAME_XIII,
    record(params = RAW_PARAMS, store = RAW_STORE, version = 1))]
pub struct RawStateTree {
    #[setting(label = "General")]
    pub raw_general: RawGeneral,
}

#[derive(Settings)]
pub struct RawGeneral {
    #[packed(flag, key = "RawOn")]
    #[setting(label = "On")]
    pub raw_on: bool,
    #[packed(key = "RawMode", max = 2, at = 0)]
    #[setting(label = "Mode")]
    pub raw_mode: u32,
    #[packed(key = "RawRow", at = 1)]
    #[setting(label = "Row", state = raw_gate)]
    pub raw_row: bool,
}

#[test]
fn a_raw_state_reaches_the_menu_unchanged() {
    let meta = Meta {
        id: "example.raw_state",
        name: "Raw state",
        author: "",
        release: "",
        help: "",
        website: None,
    };
    let provider = RawStateTree::controls(Builder::new()).finish(&meta);
    let row = unsafe { controls(provider) }
        .iter()
        .find(|row| unsafe { text(row.id) } == "raw_row")
        .unwrap();
    // The checkbox has one extension: its state.
    let state = unsafe {
        assert_eq!((*row.extensions).kind, abi::SETTING_EXT_STATE);
        &*row.extensions.cast::<abi::SettingStateExtension>()
    };
    let read = state.read_state.unwrap();
    for (mode, want) in [
        (0, 0),
        (1, abi::SETTING_VISIBLE),
        (2, abi::SETTING_VISIBLE | abi::SETTING_ENABLED),
    ] {
        RAW_MODE.set(mode);
        assert_eq!(unsafe { read(state.user) }, want, "mode {mode}");
    }
    RAW_MODE.reset();
}

#[test]
fn a_raw_state_row_is_gated_in_the_manifest() {
    assert_eq!(derived::check(&RawStateTree::ROOT), None);
    let m = &manifest::parse_all(RawStateTree::MANIFEST).unwrap()[0];
    let flags = |field: &str| m.nodes.iter().find(|n| n.field == field).unwrap().flags;
    assert_eq!(flags("raw_mode") & manifest::FLAG_GATED, 0);
    assert_eq!(
        flags("raw_row") & manifest::FLAG_GATED,
        manifest::FLAG_GATED
    );
}
