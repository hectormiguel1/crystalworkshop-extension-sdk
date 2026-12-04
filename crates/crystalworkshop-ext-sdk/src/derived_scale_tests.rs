//! The const passes at scale (`derived_table.rs`): a tree at the format's
//! row and depth caps builds its manifest and passes `check` in const
//! evaluation (no `long_running_const_eval`); the table answers exactly what
//! the original walks answer, also for invalid trees; the first broken rule
//! still wins; a tree past `table::CAP` takes the walks.
use super::encode::{field_at, field_count, field_index, flag_of, leaf, leaf_count};
use super::validate::{duplicate_row, slow_duplicate_at, slow_duplicate_key, slow_duplicate_row};
use super::*;
use crate::manifest as m;
use crate::packed::Field;
use crate::per_save;

static VALUE: Param = Param::new("Value", 0, 0, 9);
static ON: Param = Param::flag("On", false);

fn value() -> &'static Param {
    &VALUE
}
fn on() -> &'static Param {
    &ON
}
fn status() -> Cow<'static, str> {
    Cow::Borrowed("")
}

/// 32 bytes of one letter per group: value row `j` of group `g` is named
/// (field and key) by the first `j + 1` bytes of `NAMES[g]`.
const NAMES: [&str; 8] = [
    "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
    "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
    "cccccccccccccccccccccccccccccccc",
    "dddddddddddddddddddddddddddddddd",
    "eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee",
    "ffffffffffffffffffffffffffffffff",
    "gggggggggggggggggggggggggggggggg",
    "hhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhh",
];
/// The field of group `g`'s nested group row.
const CHILDREN: [&str; 8] = ["g1", "g2", "g3", "g4", "g5", "g6", "g7", ""];

const fn stored(param: fn() -> &'static Param, key: &'static str, at: u16) -> Leaf {
    Leaf {
        param,
        key,
        default: 0,
        min: 0,
        max: 9,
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

const FLAG_LEAF: Leaf = Leaf {
    max: 1,
    flag: true,
    bool_kind: true,
    shown: false,
    ..stored(on, "Enabled", 0)
};
const FLAG: Node = Node {
    field: "enabled",
    label: "",
    help: "",
    presentation: 0,
    kind: Kind::Leaf(FLAG_LEAF),
};

/// Group `g` of the cap tree: value rows `j` (group 0 from 1: its node 0
/// is the record's flag) named from `NAMES[g]`, stored at `first + j`,
/// then the row of `child`.
const fn cap_nodes<const N: usize>(
    g: usize,
    first: u16,
    child: Option<&'static Group>,
) -> [Node; N] {
    let mut out = [FLAG; N];
    let rows = if child.is_some() { N - 1 } else { N };
    let mut j = (g == 0) as usize;
    while j < rows {
        let name = NAMES[g].split_at(j + 1).0;
        out[j] = Node {
            field: name,
            label: "Value",
            help: "A value row of the cap tree",
            presentation: 0,
            kind: Kind::Leaf(stored(value, name, first + j as u16)),
        };
        j += 1;
    }
    if let Some(c) = child {
        out[rows] = Node {
            field: CHILDREN[g],
            label: "Group",
            help: "A nested group of the cap tree",
            presentation: 0,
            kind: Kind::Group(c),
        };
    }
    out
}

// 249 value rows + 7 group rows = MAX_NODES; the rows of G7 sit under 7
// groups (manifest depth 8 = MAX_DEPTH); 249 fields <= MAX_FIELDS.
const G7_NODES: [Node; 32] = cap_nodes(7, 218, None);
const G7: Group = Group {
    name: "G7",
    nodes: &G7_NODES,
};
const G6_NODES: [Node; 33] = cap_nodes(6, 186, Some(&G7));
const G6: Group = Group {
    name: "G6",
    nodes: &G6_NODES,
};
const G5_NODES: [Node; 33] = cap_nodes(5, 154, Some(&G6));
const G5: Group = Group {
    name: "G5",
    nodes: &G5_NODES,
};
const G4_NODES: [Node; 33] = cap_nodes(4, 122, Some(&G5));
const G4: Group = Group {
    name: "G4",
    nodes: &G4_NODES,
};
const G3_NODES: [Node; 33] = cap_nodes(3, 90, Some(&G4));
const G3: Group = Group {
    name: "G3",
    nodes: &G3_NODES,
};
const G2_NODES: [Node; 33] = cap_nodes(2, 58, Some(&G3));
const G2: Group = Group {
    name: "G2",
    nodes: &G2_NODES,
};
const G1_NODES: [Node; 33] = cap_nodes(1, 26, Some(&G2));
const G1: Group = Group {
    name: "G1",
    nodes: &G1_NODES,
};
const G0_NODES: [Node; 27] = cap_nodes(0, 0, Some(&G1));
const G0: Group = Group {
    name: "G0",
    nodes: &G0_NODES,
};
const CAP_ROOT: Root = Root {
    settings_id: "cap-tree",
    unit: "example.cap",
    game: abi::GAME_XIII,
    records: &[RecordSpec {
        unit: "example.cap",
        version: 1,
        global: None,
    }],
    group: &G0,
};
// The three const items `#[derive(Settings)]` emits for a root.
const CAP_LEN: usize = manifest_len(&CAP_ROOT);
static CAP_BYTES: [u8; CAP_LEN] = manifest::<CAP_LEN>(&CAP_ROOT);
const _: () = assert!(check(&CAP_ROOT).is_none());

#[test]
fn a_tree_at_the_row_and_depth_caps_builds_in_const() {
    assert_eq!(check(&CAP_ROOT), None);
    let parsed = m::parse_all(&CAP_BYTES).unwrap();
    assert_eq!(parsed.len(), 1);
    let one = &parsed[0];
    assert_eq!(one.nodes.len(), m::MAX_NODES);
    let deepest = (0..one.nodes.len()).map(|i| one.depth(i)).max();
    assert_eq!(deepest, Some(m::MAX_DEPTH));
    let mut expected: Vec<&'static str> = (1..26).map(|j| NAMES[0].split_at(j + 1).0).collect();
    for &name in &NAMES[1..] {
        expected.extend((0..32).map(|j| name.split_at(j + 1).0));
    }
    assert_eq!(expected.len(), 249);
    let fields = &one.records[0].fields;
    let keys: Vec<&str> = fields.iter().map(|f| f.key.as_str()).collect();
    assert_eq!(keys, expected);
    for n in &one.nodes {
        if let Some(v) = &n.value {
            assert_eq!(fields[usize::from(v.field.unwrap())].key, n.field);
        }
    }
    let packed: Vec<Field> = expected.iter().map(|&k| Field::new(k, 0, 0, 9)).collect();
    assert_eq!(
        one.records[0].layout_hash,
        per_save::layout_hash(1, &packed)
    );
}

fn group(name: &'static str, nodes: Vec<Node>) -> &'static Group {
    Box::leak(Box::new(Group {
        name,
        nodes: Box::leak(nodes.into_boxed_slice()),
    }))
}
fn row(field: &'static str, kind: Kind) -> Node {
    Node {
        field,
        label: "Row",
        help: "",
        presentation: 0,
        kind,
    }
}
fn value_at(field: &'static str, key: &'static str, record: u8, at: u16) -> Node {
    row(
        field,
        Kind::Leaf(Leaf {
            record,
            ..stored(value, key, at)
        }),
    )
}
fn flag_of_record(field: &'static str, record: u8) -> Node {
    row(
        field,
        Kind::Leaf(Leaf {
            record,
            ..FLAG_LEAF
        }),
    )
}
fn root(records: usize, g: &'static Group) -> Root {
    const SPEC: RecordSpec = RecordSpec {
        unit: "example.scale",
        version: 1,
        global: None,
    };
    Root {
        settings_id: "scale",
        unit: "example.scale",
        game: abi::GAME_XIII,
        records: Box::leak(vec![SPEC; records].into_boxed_slice()),
        group: g,
    }
}

/// The table answers what the original walks answer, for records 0..6 and
/// every leaf of `g`.
fn same_as_the_walks(g: &'static Group) {
    let f = table::flat(g);
    assert!(f.fits());
    for record in 0..6u8 {
        let start = table::run_start(&f, record);
        let n = table::run_len(&f, record, start);
        assert_eq!(n as u16, field_count(g, record), "record {record}");
        for k in 0..n {
            let fast = table::field(&f, start, k).map(|l| (l.key, l.record, l.at));
            let slow = field_at(g, record, k as u16).map(|l| (l.key, l.record, l.at));
            assert_eq!(fast, slow, "record {record} field {k}");
        }
        let flag = |l: Option<Leaf>| l.map(|l| (l.key, l.record));
        assert_eq!(flag(table::flag(&f, record)), flag(flag_of(g, record)));
        assert_eq!(
            table::duplicate_at(&f, record),
            slow_duplicate_at(g, record),
            "record {record}"
        );
    }
    for pos in 0..leaf_count(g) {
        let (l, _) = leaf(g, pos).unwrap();
        if !l.flag {
            assert_eq!(f.rank(pos), field_index(g, l.record, l.at), "leaf {pos}");
        }
    }
    assert_eq!(table::duplicate_key(&f), slow_duplicate_key(g));
    assert_eq!(duplicate_row(g), slow_duplicate_row(g));
}

#[test]
fn the_table_answers_what_the_walks_answer() {
    let inner = group("Inner", vec![value_at("e", "E", 0, 1)]);
    let mid = group(
        "Mid",
        vec![
            flag_of_record("on1", 1),
            value_at("c", "C", 0, 0),
            value_at("d", "D", 1, 1),
            row("inner", Kind::Group(inner)),
        ],
    );
    let hidden = Leaf {
        shown: false,
        record: 1,
        ..stored(value, "B", 0)
    };
    same_as_the_walks(group(
        "Mixed",
        vec![
            flag_of_record("on0", 0),
            value_at("a", "A", 0, 2),
            row("b", Kind::Leaf(hidden)),
            row("s", Kind::Status(status)),
            row("mid", Kind::Group(mid)),
        ],
    ));
    // Invalid trees: `at` 1 twice (field 1 has no leaf), a key and a row
    // name used twice, a record the root does not declare.
    let dup = group(
        "Dup",
        vec![value_at("x", "same", 0, 1), value_at("z", "Z", 0, 2)],
    );
    same_as_the_walks(group(
        "Twice",
        vec![
            flag_of_record("on", 0),
            value_at("x", "Same", 0, 1),
            value_at("far", "Far", 5, 0),
            row("dup", Kind::Group(dup)),
        ],
    ));
    same_as_the_walks(group("Empty", Vec::new()));
}

#[test]
fn the_first_broken_rule_still_wins() {
    let flag = || flag_of_record("on", 0);
    let a = |at| value_at("a", "A", 0, at);
    // A key twice and an `at` twice: the key rule runs first.
    let both = group("T", vec![flag(), a(0), value_at("b", "a", 0, 0)]);
    assert_eq!(check(&root(1, both)), Some(error::DUPLICATE_KEY));
    // Record 0 has an `at` twice, record 1 no flag: record 0 first.
    let first = group("T", vec![flag(), a(0), value_at("b", "B", 0, 0)]);
    assert_eq!(check(&root(2, first)), Some(error::DUPLICATE_AT));
    // Record 0 has no flag, record 1 an `at` twice: record 0 first.
    let second = group(
        "T",
        vec![
            flag_of_record("on1", 1),
            value_at("a", "A", 1, 0),
            value_at("b", "B", 1, 0),
        ],
    );
    assert_eq!(check(&root(2, second)), Some(error::FLAG));
    // An `at` twice and a row name twice: the `at` rule runs first.
    let sub = group("S", vec![value_at("a", "B", 0, 0)]);
    let rows = group("T", vec![flag(), a(0), row("sub", Kind::Group(sub))]);
    assert_eq!(check(&root(1, rows)), Some(error::DUPLICATE_AT));
    // A row name twice and a row after a group: the name rule runs first.
    let sub = group("S", vec![value_at("x", "X", 0, 1)]);
    let late = group(
        "T",
        vec![
            flag(),
            row("sub", Kind::Group(sub)),
            value_at("x", "Y", 0, 0),
        ],
    );
    assert_eq!(check(&root(1, late)), Some(error::DUPLICATE_ROW));
    // A leaf rule beats every pair rule; leaves are taken depth-first.
    let step = row(
        "s",
        Kind::Leaf(Leaf {
            step: 0,
            ..stored(value, "S", 0)
        }),
    );
    let range = row(
        "r",
        Kind::Leaf(Leaf {
            default: 10,
            ..stored(value, "a", 1)
        }),
    );
    let one = group("One", vec![step]);
    let two = group("Two", vec![range]);
    let order = |x, y| {
        group(
            "T",
            vec![
                flag(),
                a(1),
                row("x", Kind::Group(x)),
                row("y", Kind::Group(y)),
            ],
        )
    };
    assert_eq!(check(&root(1, order(one, two))), Some(error::STEP));
    assert_eq!(check(&root(1, order(two, one))), Some(error::RANGE));
}

#[test]
fn a_tree_past_the_table_takes_the_walks() {
    let keys: Vec<&'static str> = (0..table::CAP + 8)
        .map(|i| &*Box::leak(format!("k{i}").into_boxed_str()))
        .collect();
    let mut leaves = vec![flag_of_record("on", 0)];
    for (i, &key) in keys.iter().enumerate() {
        let hidden = Leaf {
            shown: false,
            ..stored(value, if i == 1 { "K0" } else { key }, i as u16)
        };
        leaves.push(row("v", Kind::Leaf(hidden)));
    }
    let wide = group("Wide", leaves);
    assert!(!table::flat(wide).fits());
    assert_eq!(check(&root(1, wide)), Some(error::DUPLICATE_KEY));
    let mut statuses = vec![flag_of_record("on", 0)];
    for (i, &key) in keys.iter().enumerate() {
        statuses.push(row(if i == 1 { "k0" } else { key }, Kind::Status(status)));
    }
    let tall = group("Tall", statuses);
    assert!(table::flat(tall).fits());
    assert_eq!(check(&root(1, tall)), Some(error::DUPLICATE_ROW));
}
