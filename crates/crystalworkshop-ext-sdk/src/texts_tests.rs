use super::*;
use crate::param::Param;
use crate::settings::{Builder, Meta};

const GIL: Entry = (
    "Gil",
    [
        "Gil", "Gil", "Gils", "Gil", "Guil", "Guiles", "ギル", "Гили", "金幣", "金币", "길",
    ],
);
const PREFIX: Entry = ("Gil {0} | ", ["Gil {0} | "; 11]);

#[test]
fn keys_are_the_menu_adapter_hash() {
    assert_eq!(key("Gil"), "$ms8b1998869903");
    assert_eq!(key("Gil {0} | "), "$ms18edac9230c3");
    assert_eq!(key("[R] "), "$ms2d66773c886d");
    assert_eq!(key("%"), "$ms984c86017900");
    assert_eq!(key("").len(), 15);
}

#[test]
fn placeholders_are_sorted_digits() {
    assert_eq!(placeholders("{1} of {0} {x} {12} {1}"), b"011".to_vec());
    assert!(placeholders("none").is_empty());
}

#[test]
fn required_lists_the_short_name_menu_and_runtime_texts() {
    static ON: Param = Param::flag("On", false);
    let p = Builder::new()
        .section("s", "Section", "")
        .param_checkbox("on", "On", "Help.", &ON)
        .finish(&Meta {
            id: "x.y",
            name: "FF13 Thing",
            author: "a",
            release: "1",
            help: "",
            website: None,
        });
    assert_eq!(
        unsafe { required(p, &["Gil", "On", ""]) },
        ["Thing", "Section", "On", "Help.", "Gil"]
    );
}

#[test]
fn problems_report_missing_empty_and_placeholder_drift() {
    assert!(problems(&["Gil", "Gil {0} | "], &[GIL, PREFIX]).is_empty());
    assert_eq!(problems(&["Nope"], &[GIL]), ["missing: \"Nope\""]);
    let mut empty = GIL;
    empty.1[7] = "";
    assert_eq!(problems(&["Gil"], &[empty]), ["\"Gil\": empty ru"]);
    let mut drift = PREFIX;
    drift.1[2] = "Gils | ";
    assert_eq!(
        problems(&["Gil {0} | "], &[drift]),
        ["\"Gil {0} | \": fr placeholders differ"]
    );
}

#[test]
fn missing_in_reads_a_text_dump() {
    let k = key("Gil");
    let mut rows = String::from("key\tlocale\ttext\n");
    for l in LOCALES {
        rows.push_str(&format!("{k}\t{l}\tGil\n"));
    }
    assert!(missing_in(&["Gil"], &rows).is_empty());
    let partial = rows.replace(&format!("{k}\tjp\tGil"), &format!("{k}\tjp\t "));
    assert_eq!(
        missing_in(&["Gil"], &partial),
        [format!("{k} jp (\"Gil\")")]
    );
    assert_eq!(missing_in(&["Gil"], "garbage").len(), 11);
}

#[test]
fn json_lines_escape_and_skip_unknown_sources() {
    let quoted: Entry = ("a \"b\"\\\n\u{1}", ["x"; 11]);
    let out = json_lines(&["Gil", "a \"b\"\\\n\u{1}", "unknown"], &[GIL, quoted]);
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines.len(), 2);
    assert!(
        lines[0].starts_with(
            "{\"key\":\"$ms8b1998869903\",\"source\":\"Gil\",\"texts\":{\"us\":\"Gil\""
        )
    );
    assert!(lines[0].contains("\"jp\":\"ギル\""));
    assert!(lines[1].contains("\"source\":\"a \\\"b\\\"\\\\\\n\\u0001\""));
}

#[test]
fn lightning_returns_checks_only_its_eight_locales() {
    assert_eq!(locales(crate::abi::GAME_XIII), &LOCALES[..]);
    assert_eq!(locales(crate::abi::GAME_XIII_2), &LOCALES[..]);
    assert_eq!(locales(crate::abi::GAME_LR), &LR_LOCALES[..]);
    assert!(LR_LOCALES.iter().all(|l| LOCALES.contains(l)));
    // LR stores uk, ru and ck as us: their columns may stay empty.
    let mut lr = GIL;
    for i in [1, 7, 9] {
        lr.1[i] = "";
    }
    assert!(problems_for(&["Gil"], &[lr], &LR_LOCALES).is_empty());
    assert_eq!(problems(&["Gil"], &[lr]).len(), 3);
    lr.1[10] = "";
    assert_eq!(
        problems_for(&["Gil"], &[lr], &LR_LOCALES),
        ["\"Gil\": empty kr"]
    );
    assert_eq!(
        problems_for(&["Nope"], &[lr], &LR_LOCALES),
        ["missing: \"Nope\""]
    );
    let k = key("Gil");
    let rows: String = LR_LOCALES
        .iter()
        .map(|l| format!("{k}\t{l}\tGil\n"))
        .collect();
    assert!(missing_for(&["Gil"], &rows, &LR_LOCALES).is_empty());
    assert_eq!(missing_in(&["Gil"], &rows).len(), 3);
    assert_eq!(missing_for(&["Gil"], "", &LR_LOCALES).len(), 8);
}

fn cli_run(
    args: &[&str],
    locales: &[&str],
    catalog: &[Entry],
    rows: Option<&str>,
) -> (ExitCode, String, String) {
    let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let read = |_: &str| rows.map(str::to_owned);
    let code = run_cli(&args, locales, &["Gil"], catalog, &read, &mut out, &mut err);
    (
        code,
        String::from_utf8(out).unwrap(),
        String::from_utf8(err).unwrap(),
    )
}

#[test]
fn the_cli_prints_the_catalog_or_checks_a_dump() {
    let (code, out, err) = cli_run(&["/x/hello_strings", "--json"], &LOCALES, &[GIL], None);
    assert_eq!(
        (code, out.lines().count(), err.as_str()),
        (ExitCode::SUCCESS, 1, "")
    );
    assert!(out.contains("\"uk\":\"Gil\""));
    // LR: only its eight locales are exported.
    let (_, out, _) = cli_run(&["hello_strings", "--json"], &LR_LOCALES, &[GIL], None);
    assert!(!out.contains("\"uk\"") && out.contains("\"kr\":\"길\""));
    let (code, out, err) = cli_run(&["hello_strings"], &LOCALES, &[GIL], None);
    assert_eq!((code, out.as_str()), (ExitCode::FAILURE, ""));
    assert_eq!(err, "usage: hello_strings DUMP.tsv | --json\n");
    let k = key("Gil");
    let full: String = LOCALES.iter().map(|l| format!("{k}\t{l}\tGil\n")).collect();
    let (code, out, err) = cli_run(
        &["hello_strings.exe", "dump.tsv"],
        &LOCALES,
        &[GIL],
        Some(&full),
    );
    assert_eq!((code, err.as_str()), (ExitCode::SUCCESS, ""));
    assert_eq!(out, "hello_strings: all 1 texts present in 11 locales\n");
    let lr: String = LR_LOCALES
        .iter()
        .map(|l| format!("{k}\t{l}\tGil\n"))
        .collect();
    let (code, out, _) = cli_run(
        &["hello_strings", "dump.tsv"],
        &LR_LOCALES,
        &[GIL],
        Some(&lr),
    );
    assert_eq!(
        (code, out.as_str()),
        (
            ExitCode::SUCCESS,
            "hello_strings: all 1 texts present in 8 locales\n"
        )
    );
    let (code, out, err) = cli_run(&["hello_strings", "dump.tsv"], &LOCALES, &[], Some(&lr));
    assert_eq!((code, out.as_str()), (ExitCode::FAILURE, ""));
    assert_eq!(err.lines().count(), 4);
    assert!(err.starts_with("hello_strings: missing: \"Gil\"\nhello_strings: $ms8b1998869903 uk"));
    // No program name at all.
    let (code, _, err) = cli_run(&[], &LOCALES, &[GIL], None);
    assert_eq!(
        (code, err.as_str()),
        (ExitCode::FAILURE, "usage: texts DUMP.tsv | --json\n")
    );
}

#[test]
fn cli_reads_the_process_arguments() {
    // The test binary's arguments never name a readable dump: usage, failure.
    assert_eq!(cli(&LOCALES, &["Gil"], &[GIL]), ExitCode::FAILURE);
}

#[test]
fn ready_made_ids_are_not_hashed_again() {
    assert_eq!(key("$md0123456789ab"), "$md0123456789ab");
    assert_eq!(
        key("$0123456789abcde"),
        "$0123456789abcde",
        "16 bytes is still an id"
    );
    assert_ne!(
        key("$0123456789abcdef"),
        "$0123456789abcdef",
        "17 bytes is a source"
    );
    assert_eq!(key("Gil"), "$ms8b1998869903");
}

#[test]
fn with_ids_keys_a_sources_translations_by_its_id() {
    let catalog = [GIL, PREFIX];
    let ids = [("$md00000000000a", "Gil"), ("$md00000000000b", "Nope")];
    let all = with_ids(&catalog, &ids);
    assert_eq!(all.len(), 3);
    assert_eq!(all[2], ("$md00000000000a", GIL.1));
    assert!(problems(&["$md00000000000a", "Gil"], &all).is_empty());
    assert_eq!(
        problems(&["$md00000000000b"], &all),
        ["missing: \"$md00000000000b\""]
    );
    let json = json_lines(&["$md00000000000a"], &all);
    assert!(json.starts_with("{\"key\":\"$md00000000000a\""), "{json}");
}
