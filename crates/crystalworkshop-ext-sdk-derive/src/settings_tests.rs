use super::*;
use crate::settings_emit::emit;
use crate::settings_record::{GLOBAL_NEEDS, GLOBAL_ONLY};

fn tree(src: &str) -> syn::Result<Tree> {
    parse(&syn::parse_str::<DeriveInput>(src).unwrap())
}
fn out(src: &str) -> String {
    match tree(src) {
        Ok(t) => emit(&t).to_string(),
        Err(e) => format!("error: {e}"),
    }
}
const ROOT: &str = "#[settings(id = \"test-tree\", unit = UNIT, game = GAME, record(params = PARAMS, store = STORE, version = 1))] pub struct Tree { #[setting(label = \"General\")] pub general: General }";

fn leaf(f: &Field) -> &Leaf {
    match &f.kind {
        FieldKind::Leaf(l) => l,
        _ => panic!("not a leaf"),
    }
}

#[test]
fn a_root_expands_its_records_manifest_and_rows() {
    let o = out(ROOT);
    for want in [
        "SettingsGroup for Tree",
        "const ROOT",
        "\"test-tree\"",
        "MANIFEST",
        "fn controls",
        "fn texts",
        "__CWSET_LEN_TREE",
        "\".cwset\"",
        "static PARAMS",
        "static STORE",
        "Kind :: Group",
        "check",
    ] {
        assert!(o.contains(want), "{want} in {o}");
    }
}

#[test]
fn a_leaf_gets_its_static_defaults_and_row() {
    let src = "pub struct G { #[packed(at = 3)] #[setting(label = \"Verbose\", suffix = \"%\")] pub verbose_log: bool, #[packed(flag, on_change = refresh)] pub on: bool }";
    let o = out(src);
    for want in [
        "static VERBOSE_LOG",
        "\"VerboseLog\"",
        "at : 3",
        "Display",
        "static ON",
        "with_on_change (refresh)",
        "flag : true",
    ] {
        assert!(o.contains(want), "{want} in {o}");
    }
    assert!(!o.contains("ROOT"), "{o}");

    let t = tree(src).unwrap();
    let v = leaf(&t.fields[0]);
    assert!(v.shown);
    assert!(v.is_bool);
    assert_eq!(v.param.to_string(), "VERBOSE_LOG");
    assert_eq!(v.max.to_string(), "1");
    assert_eq!(v.default.to_string(), "0");
    let f = leaf(&t.fields[1]);
    assert!(f.at.is_none());
    assert!(!f.shown);
}

#[test]
fn the_last_value_wins_and_options_accumulate() {
    let t = tree("pub struct G { #[packed(key = \"K\", default = 1, max = 2, at = 0)] #[packed(default = 0)] #[setting(label = \"L\", option = \"A\", option = \"B\", option = \"C\")] pub k: u8 }").unwrap();
    let l = leaf(&t.fields[0]);
    assert_eq!(l.default.to_string(), "0");
    assert_eq!(l.options.len(), 3);
    assert_eq!(l.key.value(), "K");
}

#[test]
fn statuses_and_groups_are_recognised() {
    let t = tree("pub struct G { #[setting(status = st, label = \"S\")] pub s: Status, #[setting(label = \"Sub\", help = \"H\", presentation = ADV)] pub sub: Sub }").unwrap();
    assert!(matches!(t.fields[0].kind, FieldKind::Status(_)));
    assert!(matches!(t.fields[1].kind, FieldKind::Group));
    assert_eq!(
        t.fields[1].help.as_ref().map(|h| h.value()),
        Some("H".to_string())
    );
    assert!(t.fields[1].presentation.is_some());
}

#[test]
fn rejects_malformed_trees() {
    for (src, want) in [
        ("struct G<T> { a: T }", NOT_A_TREE),
        ("struct T(u8);", NOT_A_TREE),
        ("struct G { #[packed(flag)] a: u8 }", FLAG_BOOL),
        ("struct G { #[packed(at = 0)] a: u8 }", NO_MAX),
        ("struct G { #[packed(max = 5)] a: u8 }", NO_AT),
        (
            "struct G { #[packed(at = 0)] #[setting(label = \"x\", option = \"A\")] a: bool }",
            OPTIONS_BOOL,
        ),
        (
            "struct G { #[packed(at = 0)] #[setting(help = \"h\")] a: bool }",
            NEEDS_LABEL,
        ),
        (
            "struct G { #[packed(at = 0, max = 3)] #[setting(label = \"x\", switch)] a: u8 }",
            SWITCH_BOOL,
        ),
        ("struct G { #[setting(status = f)] a: Status }", NEEDS_LABEL),
        (
            "struct G { #[setting(status = f, label = \"x\")] #[packed(at = 0)] a: bool }",
            STATUS_PACKED,
        ),
        ("struct G { sub: Sub }", NEEDS_LABEL),
        (
            "struct G { #[setting(label = \"x\", step = 2)] sub: Sub }",
            GROUP_ATTRS,
        ),
        (
            "struct G { #[setting(label = \"x\")] sub: Sub, #[packed(at = 0)] #[setting(label = \"y\")] a: bool }",
            ORDER,
        ),
        ("#[settings(id = \"x\", unit = U)] struct G { }", ROOT_NEEDS),
        (
            "#[settings(id = \"x\", unit = U, game = G, record(params = P, version = 1))] struct G { }",
            RECORD_NEEDS,
        ),
        (
            "#[settings(id = \"Bad Id\", unit = U, game = G)] struct G { }",
            BAD_ID,
        ),
        (
            "struct G { #[packed(bogus)] a: bool }",
            "expected one of: [\"key\"",
        ),
        (
            "struct G { #[setting(bogus = 1)] a: Sub }",
            "expected one of: [\"label\"",
        ),
    ] {
        let o = out(src);
        assert!(o.contains(want), "{src}: {o}");
    }
}

#[test]
fn a_hidden_leaf_may_follow_a_group() {
    assert!(
        tree("struct G { #[setting(label = \"x\")] sub: Sub, #[packed(at = 0)] a: bool }").is_ok()
    );
}

const GLOBAL_ROOT: &str = "#[settings(id = \"test-global\", unit = UNIT, game = GAME, record(global, params = GLOBAL_PARAMS, version = 1, region = REGION, schema = 2))] pub struct Tree { #[setting(label = \"General\")] pub general: General }";

#[test]
fn a_global_record_expands_to_a_global_adapter() {
    let o = out(GLOBAL_ROOT);
    for want in [
        "static GLOBAL_PARAMS",
        "Global :: new",
        "GlobalSpec",
        "unit : REGION",
        "(2) as u32",
    ] {
        assert!(o.contains(want), "{want} in {o}");
    }
    assert!(!o.contains("PerSave"), "{o}");
    let t = tree(GLOBAL_ROOT).unwrap();
    let r = &t.root.as_ref().unwrap().records[0];
    assert!(r.global.is_some());
    assert!(r.store.is_none());
}

#[test]
fn a_per_save_record_keeps_its_store() {
    let t = tree(ROOT).unwrap();
    let r = &t.root.as_ref().unwrap().records[0];
    assert!(r.global.is_none());
    assert_eq!(
        r.store.as_ref().map(|s| s.to_string()),
        Some("STORE".to_string())
    );
    assert!(out(ROOT).contains("global : :: core :: option :: Option :: None"));
}

#[test]
fn signed_bounds_go_through_the_bias() {
    let o = out(
        "pub struct G { #[packed(default = ZERO, min = MIN, max = MAX, at = 0)] #[setting(label = \"Offset\")] pub offset: i32 }",
    );
    for want in [
        "bias ((MIN) as i64)",
        "((ZERO) as i64 +",
        "((MAX) as i64 +",
        "min : (MIN) as i64",
    ] {
        assert!(o.contains(want), "{want} in {o}");
    }
}

#[test]
fn rejects_malformed_global_records() {
    for (src, want) in [
        (
            "#[settings(id = \"x\", unit = U, game = G, record(global, params = P, version = 1, schema = 2))] struct G { }",
            GLOBAL_NEEDS,
        ),
        (
            "#[settings(id = \"x\", unit = U, game = G, record(global, params = P, version = 1, region = R))] struct G { }",
            GLOBAL_NEEDS,
        ),
        (
            "#[settings(id = \"x\", unit = U, game = G, record(global, version = 1, region = R, schema = 2))] struct G { }",
            GLOBAL_NEEDS,
        ),
        (
            "#[settings(id = \"x\", unit = U, game = G, record(global, params = P, store = S, version = 1, region = R, schema = 2))] struct G { }",
            GLOBAL_NEEDS,
        ),
        (
            "#[settings(id = \"x\", unit = U, game = G, record(global, params = P, version = 1, region = R, schema = 2, unit = U))] struct G { }",
            GLOBAL_NEEDS,
        ),
        (
            "#[settings(id = \"x\", unit = U, game = G, record(params = P, store = S, version = 1, region = R))] struct G { }",
            GLOBAL_ONLY,
        ),
        (
            "#[settings(id = \"x\", unit = U, game = G, record(params = P, store = S, version = 1, schema = 2))] struct G { }",
            GLOBAL_ONLY,
        ),
        (
            "#[settings(id = \"x\", unit = U, game = G, record(bogus))] struct G { }",
            "expected one of: [\"params\"",
        ),
    ] {
        let o = out(src);
        assert!(o.contains(want), "{src}: {o}");
    }
}

#[test]
fn a_state_row_emits_its_raw_callback() {
    let src = "pub struct G { #[packed(at = 0)] #[setting(label = \"Row\", state = gates::row)] pub row: bool }";
    let o = out(src);
    assert!(
        o.contains("state : :: core :: option :: Option :: Some (gates :: row as fn () -> u32)"),
        "{o}"
    );
    assert!(leaf(&tree(src).unwrap().fields[0]).state.is_some());
    let plain = out("pub struct G { #[packed(at = 0)] #[setting(label = \"Row\")] pub row: bool }");
    assert!(
        plain.contains("state : :: core :: option :: Option :: None"),
        "{plain}"
    );
}

#[test]
fn rejects_a_misplaced_or_doubled_state() {
    for (src, want) in [
        (
            "struct G { #[setting(label = \"Group\", state = g)] child: Sub }",
            STATE_LEAF,
        ),
        (
            "struct G { #[setting(status = f, label = \"S\", state = g)] s: Status }",
            STATE_LEAF,
        ),
        (
            "struct G { #[packed(at = 0)] #[setting(state = g)] a: bool }",
            STATE_LEAF,
        ),
        (
            "struct G { #[packed(at = 0)] #[setting(label = \"x\", enabled_when = on, state = g)] a: bool }",
            STATE_EXCLUSIVE,
        ),
    ] {
        let o = out(src);
        assert!(o.contains(want), "{src}: {o}");
    }
}
