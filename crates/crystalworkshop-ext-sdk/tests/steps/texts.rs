//! Steps of `texts.feature`.
use super::Sdk;
use crystalworkshop_ext_sdk::param::Param;
use crystalworkshop_ext_sdk::settings::{Builder, Meta};
use crystalworkshop_ext_sdk::texts::{self, Entry, LOCALES};
use cucumber::then;
use std::borrow::Cow;

const GIL: Entry = (
    "Gil",
    [
        "Gil", "Gil", "Gils", "Gil", "Guil", "Guiles", "ギル", "Гили", "金幣", "金币", "길",
    ],
);

#[then(expr = "the key of {string} is {string}")]
fn key_of(_: &mut Sdk, source: String, key: String) {
    assert_eq!(texts::key(&source), key);
}

#[then("placeholders are the sorted single digits in braces")]
fn placeholders(_: &mut Sdk) {
    assert_eq!(texts::placeholders("{1} {0} {x} {10} {1}"), b"011".to_vec());
}

#[then(
    "a provider's looked-up strings are its short name, labels, help, options and affixes without status rows"
)]
fn required(_: &mut Sdk) {
    static LEVEL: Param = Param::new("Level", 1, 0, 9);
    static MODE: Param = Param::new("Mode", 0, 0, 1);
    let p = Builder::new()
        .status("st", "Status", || Cow::Borrowed("x"))
        .section("s", "Section", "Help.")
        .param_integer("l", "Level", "Help.", 1, &LEVEL)
        .display("Lv ", "%", 0)
        .param_combo("m", "Mode", "", &["A", "B"], &MODE)
        .finish(&Meta {
            id: "a.b",
            name: "FF13 Thing",
            author: "x",
            release: "1",
            help: "",
            website: None,
        });
    assert_eq!(
        unsafe { texts::required(p, &["Gil", "A"]) },
        [
            "Thing", "Section", "Help.", "Level", "Lv ", "%", "Mode", "A", "B", "Gil"
        ]
    );
}

#[then("a complete catalog has no problems, a missing, empty or drifted entry is reported")]
fn problems(_: &mut Sdk) {
    assert!(texts::problems(&["Gil"], &[GIL]).is_empty());
    assert_eq!(texts::problems(&["Nope"], &[GIL]).len(), 1);
    let mut e = GIL;
    e.1[0] = "";
    assert_eq!(texts::problems(&["Gil"], &[e]), ["\"Gil\": empty us"]);
    let d: Entry = (
        "{0} x",
        [
            "{0} x", "x", "{0}", "{0}", "{0}", "{0}", "{0}", "{0}", "{0}", "{0}", "{0}",
        ],
    );
    assert_eq!(
        texts::problems(&["{0} x"], &[d]),
        ["\"{0} x\": uk placeholders differ"]
    );
}

#[then("a container dump missing a locale fails the check")]
fn dump(_: &mut Sdk) {
    let k = texts::key("Gil");
    let rows: String = LOCALES
        .iter()
        .filter(|l| **l != "kr")
        .map(|l| format!("{k}\t{l}\tGil\n"))
        .collect();
    assert_eq!(
        texts::missing_in(&["Gil"], &rows),
        [format!("{k} kr (\"Gil\")")]
    );
}

#[then("the catalog is exported as escaped JSON lines")]
fn json(_: &mut Sdk) {
    let q: Entry = ("a\"\\\n\u{2}", ["y"; 11]);
    let out = texts::json_lines(&["Gil", "a\"\\\n\u{2}", "none"], &[GIL, q]);
    assert_eq!(out.lines().count(), 2);
    assert!(out.contains("\\\"\\\\\\n\\u0002"));
}

#[then("LIGHTNING RETURNS checks its catalog and its container in its eight locales only")]
fn lr_locales(_: &mut Sdk) {
    use crystalworkshop_ext_sdk::abi::{GAME_LR, GAME_XIII};
    assert_eq!(texts::locales(GAME_LR), texts::LR_LOCALES);
    assert_eq!(texts::locales(GAME_XIII), LOCALES);
    let mut e = GIL;
    e.1[1] = "";
    e.1[7] = "";
    e.1[9] = "";
    assert!(texts::problems_for(&["Gil"], &[e], &texts::LR_LOCALES).is_empty());
    assert_eq!(texts::problems_for(&["Gil"], &[e], &LOCALES).len(), 3);
    e.1[2] = "{0}";
    assert_eq!(
        texts::problems_for(&["Gil"], &[e], &texts::LR_LOCALES),
        ["\"Gil\": fr placeholders differ"]
    );
    let k = texts::key("Gil");
    let rows: String = texts::LR_LOCALES
        .iter()
        .map(|l| format!("{k}\t{l}\tGil\n"))
        .collect();
    assert!(texts::missing_for(&["Gil"], &rows, &texts::LR_LOCALES).is_empty());
    assert_eq!(texts::missing_for(&["Gil"], &rows, &LOCALES).len(), 3);
}

#[then("the texts tool prints the catalog, checks a dump or shows its usage")]
fn texts_tool(_: &mut Sdk) {
    use std::process::ExitCode;
    let k = texts::key("Gil");
    let dump: String = LOCALES.iter().map(|l| format!("{k}\t{l}\tGil\n")).collect();
    let run = |args: &[&str], locales: &[&str], catalog: &[Entry]| {
        let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
        let read = |path: &str| (path == "dump.tsv").then(|| dump.clone());
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let code = texts::run_cli(&args, locales, &["Gil"], catalog, &read, &mut out, &mut err);
        (
            code,
            String::from_utf8(out).unwrap(),
            String::from_utf8(err).unwrap(),
        )
    };
    let (code, out, _) = run(&["unit_strings", "--json"], &texts::LR_LOCALES, &[GIL]);
    assert_eq!(code, ExitCode::SUCCESS);
    assert!(out.contains("\"jp\":\"ギル\"") && !out.contains("\"ru\""));
    let (code, out, _) = run(&["bin/unit_strings.exe", "dump.tsv"], &LOCALES, &[GIL]);
    assert_eq!(
        (code, out.as_str()),
        (
            ExitCode::SUCCESS,
            "unit_strings: all 1 texts present in 11 locales\n"
        )
    );
    let (code, _, err) = run(&["unit_strings", "dump.tsv"], &LOCALES, &[]);
    assert_eq!(
        (code, err.as_str()),
        (ExitCode::FAILURE, "unit_strings: missing: \"Gil\"\n")
    );
    let (code, _, err) = run(&["unit_strings", "other.tsv"], &LOCALES, &[GIL]);
    assert_eq!(
        (code, err.as_str()),
        (ExitCode::FAILURE, "usage: unit_strings DUMP.tsv | --json\n")
    );
    let (_, _, err) = run(&[], &LOCALES, &[GIL]);
    assert_eq!(err, "usage: texts DUMP.tsv | --json\n");
    // The runner's own arguments name no dump.
    assert_eq!(texts::cli(&LOCALES, &["Gil"], &[GIL]), ExitCode::FAILURE);
}
