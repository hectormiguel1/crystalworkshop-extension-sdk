//! `derived::check` names the first broken rule of a tree (split from
//! `derived_tests.rs`, which holds the fixtures this module reuses).
use super::*;

#[test]
fn check_names_the_first_broken_rule() {
    let flag_keyed = |field: &'static str, key: &'static str| {
        node(
            field,
            "On",
            "",
            Kind::Leaf(Leaf {
                flag: true,
                bool_kind: true,
                ..leaf(|| &ON, key, (0, 0, 1), 0)
            }),
        )
    };
    let flag_node = || flag_keyed("on", "On");
    let group_of = |name: &'static str, nodes: Vec<Node>| {
        leak(Group {
            name,
            nodes: Box::leak(nodes.into_boxed_slice()),
        })
    };

    assert_eq!(
        check(&root_of(group_of(
            "T",
            vec![
                flag_keyed("on", "A"),
                node("x", "X", "", Kind::Leaf(leaf(|| &LEVEL, "a", (5, 1, 9), 0))),
            ]
        ))),
        Some(error::DUPLICATE_KEY)
    );
    assert_eq!(
        check(&root_of(group_of(
            "T",
            vec![node(
                "level",
                "Level",
                "",
                Kind::Leaf(leaf(|| &LEVEL, "Level", (5, 1, 9), 0))
            )]
        ))),
        Some(error::FLAG)
    );
    assert_eq!(
        check(&root_of(group_of(
            "T",
            vec![
                flag_node(),
                node(
                    "a",
                    "A",
                    "",
                    Kind::Leaf(leaf(|| &LEVEL, "Level", (5, 1, 9), 0))
                ),
                node(
                    "b",
                    "B",
                    "",
                    Kind::Leaf(leaf(|| &COUNT, "Count", (10, 0, 100), 0))
                ),
            ]
        ))),
        Some(error::DUPLICATE_AT)
    );
    assert_eq!(
        check(&root_of(group_of(
            "T",
            vec![
                flag_node(),
                node(
                    "level",
                    "Level",
                    "",
                    Kind::Leaf(Leaf {
                        record: 1,
                        ..leaf(|| &LEVEL, "Level", (5, 1, 9), 0)
                    })
                ),
            ]
        ))),
        Some(error::NO_RECORD)
    );
    assert_eq!(
        check(&root_of(group_of(
            "T",
            vec![
                node("g", "G", "", Kind::Group(group_of("G", vec![]))),
                flag_node(),
            ]
        ))),
        Some(error::ORDER)
    );
    assert_eq!(
        check(&root_of(group_of(
            "T",
            vec![
                flag_node(),
                node(
                    "mode",
                    "Mode",
                    "",
                    Kind::Leaf(Leaf {
                        bool_kind: true,
                        ..leaf(|| &MODE, "Mode", (0, 0, 2), 0)
                    })
                ),
            ]
        ))),
        Some(error::BOOL)
    );
    assert_eq!(
        check(&root_of(group_of(
            "T",
            vec![
                flag_node(),
                node(
                    "mode",
                    "Mode",
                    "",
                    Kind::Leaf(Leaf {
                        options: &["A"],
                        ..leaf(|| &MODE, "Mode", (0, 0, 2), 0)
                    })
                ),
            ]
        ))),
        Some(error::CHOICE)
    );
    assert_eq!(
        check(&Root {
            settings_id: "Bad Id",
            ..ROOT
        }),
        Some(error::ID)
    );
    assert_eq!(check(&Root { game: 0, ..ROOT }), Some(error::GAME));

    let mut inner = group_of("G8", vec![flag_node()]);
    for i in (0..8).rev() {
        let field: &'static str = Box::leak(format!("g{i}").into_boxed_str());
        inner = group_of("G", vec![node(field, "G", "", Kind::Group(inner))]);
    }
    assert_eq!(
        check(&root_of(group_of(
            "T",
            vec![node("g", "G", "", Kind::Group(inner))]
        ))),
        Some(error::DEPTH)
    );

    let ga = group_of("A", vec![flag_keyed("x", "On")]);
    let gb = group_of(
        "B",
        vec![node(
            "x",
            "X",
            "",
            Kind::Leaf(leaf(|| &LEVEL, "Level", (5, 1, 9), 0)),
        )],
    );
    assert_eq!(
        check(&root_of(group_of(
            "T",
            vec![
                node("a", "A", "", Kind::Group(ga)),
                node("b", "B", "", Kind::Group(gb)),
            ]
        ))),
        Some(error::DUPLICATE_ROW)
    );
    assert_eq!(
        check(&root_of(group_of(
            "T",
            vec![
                flag_node(),
                node(
                    "level",
                    "Level",
                    "",
                    Kind::Leaf(Leaf {
                        step: 0,
                        ..leaf(|| &LEVEL, "Level", (5, 1, 9), 0)
                    })
                ),
            ]
        ))),
        Some(error::STEP)
    );
}

/// The record's flag of the depth trees (hidden: no manifest node).
const DEPTH_FLAG: Node = node(
    "on",
    "On",
    "",
    Kind::Leaf(Leaf {
        flag: true,
        bool_kind: true,
        shown: false,
        ..leaf(|| &ON, "TreeOn", (0, 0, 1), 0)
    }),
);
/// A shown value row of the depth trees.
const DEPTH_VALUE: Node = node(
    "v",
    "V",
    "",
    Kind::Leaf(leaf(|| &LEVEL, "Level", (5, 1, 9), 1)),
);
/// The same field hidden (no manifest node).
const DEPTH_HIDDEN: Node = node(
    "v",
    "V",
    "",
    Kind::Leaf(Leaf {
        shown: false,
        ..leaf(|| &LEVEL, "Level", (5, 1, 9), 1)
    }),
);

// The deepest tree the reader accepts: rows `d1` (level 1) .. `d7` (level
// 7) open the nested groups D1..D7; `v` in D7 sits at level 8 = MAX_DEPTH.
const D7: Group = Group {
    name: "D7",
    nodes: &[DEPTH_VALUE],
};
const D6: Group = Group {
    name: "D6",
    nodes: &[node("d7", "D", "", Kind::Group(&D7))],
};
const D5: Group = Group {
    name: "D5",
    nodes: &[node("d6", "D", "", Kind::Group(&D6))],
};
const D4: Group = Group {
    name: "D4",
    nodes: &[node("d5", "D", "", Kind::Group(&D5))],
};
const D3: Group = Group {
    name: "D3",
    nodes: &[node("d4", "D", "", Kind::Group(&D4))],
};
const D2: Group = Group {
    name: "D2",
    nodes: &[node("d3", "D", "", Kind::Group(&D3))],
};
const D1: Group = Group {
    name: "D1",
    nodes: &[node("d2", "D", "", Kind::Group(&D2))],
};
const D0: Group = Group {
    name: "D0",
    nodes: &[DEPTH_FLAG, node("d1", "D", "", Kind::Group(&D1))],
};
const DEEPEST: Root = Root { group: &D0, ..ROOT };
// The const items `#[derive(Settings)]` emits for a root.
const DEEPEST_LEN: usize = manifest_len(&DEEPEST);
static DEEPEST_BYTES: [u8; DEEPEST_LEN] = manifest::<DEEPEST_LEN>(&DEEPEST);
const _: () = assert!(check(&DEEPEST).is_none());

#[test]
fn the_deepest_accepted_tree_decodes() {
    assert_eq!(check(&DEEPEST), None);
    let parsed = crate::manifest::parse_all(&DEEPEST_BYTES).unwrap();
    assert_eq!(parsed.len(), 1);
    let one = &parsed[0];
    // d1..d7 and v; the hidden flag is no node.
    assert_eq!(one.nodes.len(), 8);
    let deepest = (0..one.nodes.len()).max_by_key(|&i| one.depth(i)).unwrap();
    assert_eq!(one.depth(deepest), crate::manifest::MAX_DEPTH);
    assert_eq!(one.nodes[deepest].field, "v");
}

/// A leaked group of `nodes`.
fn boxed_group(name: &'static str, nodes: Vec<Node>) -> &'static Group {
    leak(Group {
        name,
        nodes: Box::leak(nodes.into_boxed_slice()),
    })
}

/// A root group: the hidden flag and a row `d1` opening `groups` nested
/// groups; the innermost holds `last`, which, when shown, sits at level
/// `groups + 1`.
fn nest(groups: usize, last: Node) -> &'static Group {
    let mut inner = boxed_group("Innermost", vec![last]);
    for k in (1..groups).rev() {
        let name: &'static str = Box::leak(format!("D{k}").into_boxed_str());
        let field: &'static str = Box::leak(format!("d{}", k + 1).into_boxed_str());
        inner = boxed_group(name, vec![node(field, "D", "", Kind::Group(inner))]);
    }
    boxed_group(
        "Top",
        vec![DEPTH_FLAG, node("d1", "D", "", Kind::Group(inner))],
    )
}

#[test]
fn rows_one_level_past_the_reader_are_refused() {
    // 7 groups: the row at level 8 = MAX_DEPTH (the run-time twin of
    // DEEPEST).
    assert_eq!(check(&root_of(nest(7, DEPTH_VALUE))), None);
    // 8 groups: the row at level 9, which the reader refuses with
    // `Error::Depth` (accepted by `check` before WAVE F1).
    assert_eq!(check(&root_of(nest(8, DEPTH_VALUE))), Some(error::DEPTH));
    assert_eq!(check(&root_of(nest(9, DEPTH_VALUE))), Some(error::DEPTH));
    // 8 groups around a hidden field only: no node at level 9.
    assert_eq!(check(&root_of(nest(8, DEPTH_HIDDEN))), None);
}

#[test]
fn the_depth_error_states_the_reader_limit() {
    let max = crate::manifest::MAX_DEPTH;
    assert!(error::DEPTH.contains(&format!("deeper than {max} levels")));
    assert!(error::DEPTH.contains(&format!("at most {} groups", max - 1)));
}
