//! Decoder tests over hand-built manifest bytes.
use super::*;
use crate::per_save;

fn s(text: &str) -> Vec<u8> {
    let mut v = (text.len() as u16).to_le_bytes().to_vec();
    v.extend(text.as_bytes());
    v
}

/// `(key, default, min, max)` fields of a record with flag role 1.
fn record(hash: u32, fields: &[(&str, i64, i64, i64)]) -> Vec<u8> {
    let mut v = s("example.unit");
    v.extend([1, ROLE_SETTING, 0]);
    v.extend(hash.to_le_bytes());
    v.extend((fields.len() as u16).to_le_bytes());
    for (key, default, min, max) in fields {
        v.extend(s(key));
        v.extend(default.to_le_bytes());
        v.extend(min.to_le_bytes());
        v.extend(max.to_le_bytes());
    }
    v
}

fn group(parent: u16, field: &str, switch: u16) -> Vec<u8> {
    let mut v = parent.to_le_bytes().to_vec();
    v.extend([KIND_GROUP, 0]);
    v.extend(s(field));
    v.extend(s("$md000000000001"));
    v.extend(s(""));
    v.extend(switch.to_le_bytes());
    v
}

fn value(
    parent: u16,
    kind: u8,
    field: &str,
    field_index: u16,
    step: i64,
    options: &[&str],
) -> Vec<u8> {
    let mut v = parent.to_le_bytes().to_vec();
    v.extend([kind, 0]);
    v.extend(s(field));
    v.extend(s("$md000000000002"));
    v.extend(s(""));
    v.extend(s(""));
    v.extend(s("$ms984c86017900"));
    v.push(0);
    v.extend(step.to_le_bytes());
    v.push(0);
    v.extend(field_index.to_le_bytes());
    v.extend((options.len() as u16).to_le_bytes());
    for o in options {
        v.extend(s(o));
    }
    v
}

fn blob(records: &[Vec<u8>], nodes: &[Vec<u8>]) -> Vec<u8> {
    let mut body = vec![1, SCOPE_PER_SAVE];
    body.extend(s("test-tree"));
    body.extend(s("example.unit"));
    body.push(records.len() as u8);
    for r in records {
        body.extend(r);
    }
    body.extend((nodes.len() as u16).to_le_bytes());
    for n in nodes {
        body.extend(n);
    }
    let mut v = MAGIC.to_vec();
    v.extend(FORMAT.to_le_bytes());
    v.extend([0, 0]);
    v.extend(((HEADER_BYTES + body.len()) as u32).to_le_bytes());
    v.extend(body);
    v
}

const FIELDS: [(&str, i64, i64, i64); 2] = [("Level", 5, 1, 9), ("Mode", 0, 0, 2)];

fn hash_of(fields: &[(&str, i64, i64, i64)]) -> u32 {
    let specs: Vec<FieldSpec> = fields
        .iter()
        .map(|(k, d, lo, hi)| FieldSpec {
            key: k.to_string(),
            default: *d,
            min: *lo,
            max: *hi,
        })
        .collect();
    layout_hash(1, &specs)
}

/// A valid manifest: group "g" (switch = node 1), checkbox "on" (the
/// flag), integer "level" (field 0), choice "mode" (field 1, 3 options).
fn sample() -> Vec<u8> {
    blob(
        &[record(hash_of(&FIELDS), &FIELDS)],
        &[
            group(NONE, "g", 1),
            value(0, KIND_CHECKBOX, "on", NONE, 1, &[]),
            value(0, KIND_INTEGER, "level", 0, 2, &[]),
            value(0, KIND_CHOICE, "mode", 1, 1, &["$msa", "$msb", "$msc"]),
        ],
    )
}

#[test]
fn layout_hash_is_the_per_save_hash() {
    let fields = [
        crate::packed::Field::new("Level", 5, 1, 9),
        crate::packed::Field::new("Mode", 0, 0, 2),
    ];
    assert_eq!(hash_of(&FIELDS), per_save::layout_hash(1, &fields));
}

#[test]
fn parses_a_hand_built_manifest() {
    let raw = sample();
    let (m, used) = parse(&raw).unwrap();
    assert_eq!(used, raw.len());
    assert_eq!(m.game, 1);
    assert_eq!(m.scope, SCOPE_PER_SAVE);
    assert_eq!(m.settings_id, "test-tree");
    assert_eq!(m.unit, "example.unit");

    assert_eq!(m.records.len(), 1);
    let r = &m.records[0];
    assert_eq!(r.flag_role, ROLE_SETTING);
    assert!(!r.flag_default);
    assert_eq!(r.fields[1].key, "Mode");
    assert_eq!(r.region_id(), Some("example.unit.per_save".into()));
    assert_eq!(r.payload_bytes(), 1);
    assert_eq!(r.record_bytes(), 6);

    assert_eq!(m.nodes.len(), 4);
    assert_eq!(m.nodes[0].switch, Some(1));
    assert_eq!(m.nodes[1].value.as_ref().unwrap().field, None);
    assert_eq!(m.nodes[2].value.as_ref().unwrap().step, 2);
    assert_eq!(m.nodes[2].value.as_ref().unwrap().suffix, "$ms984c86017900");
    assert_eq!(m.nodes[3].value.as_ref().unwrap().options.len(), 3);

    let top: Vec<usize> = m.children(None).into_iter().map(|(i, _)| i).collect();
    assert_eq!(top, vec![0]);
    let children: Vec<usize> = m.children(Some(0)).into_iter().map(|(i, _)| i).collect();
    assert_eq!(children, vec![1, 2, 3]);
    assert_eq!(m.depth(3), 2);
}

#[test]
fn parse_all_skips_padding_and_reads_two_blobs() {
    let mut section = vec![0, 0];
    section.extend(sample());
    section.extend([0; 5]);
    section.extend(sample());
    section.extend([0; 7]);

    assert_eq!(parse_all(&section).unwrap().len(), 2);
    assert!(parse_all(&[]).unwrap().is_empty());
    assert_eq!(parse_all(&[0, 0, 7]), Err(Error::Truncated));
}

#[test]
fn refuses_a_bad_header() {
    let mut b = sample();
    b[0] ^= 0xff;
    assert_eq!(parse(&b), Err(Error::Magic));

    let mut b = sample();
    b[8..10].copy_from_slice(&2u16.to_le_bytes());
    assert_eq!(parse(&b), Err(Error::Format(2)));

    let mut b = sample();
    b[10] = 1;
    assert_eq!(parse(&b), Err(Error::Reserved));

    let mut b = sample();
    b[12..16].copy_from_slice(&8u32.to_le_bytes());
    assert_eq!(parse(&b), Err(Error::Length));

    let mut b = sample();
    b[12..16].copy_from_slice(&70_000u32.to_le_bytes());
    assert_eq!(parse(&b), Err(Error::TooLarge));

    let mut b = sample();
    let total = (b.len() + 1) as u32;
    b[12..16].copy_from_slice(&total.to_le_bytes());
    assert_eq!(parse(&b), Err(Error::Truncated));
}

#[test]
fn every_truncation_is_refused() {
    let raw = sample();
    for n in 0..raw.len() {
        assert!(
            parse(&raw[..n]).is_err(),
            "expected truncation error at {n}"
        );
    }
}

#[test]
fn refuses_trailing_bytes() {
    let mut b = sample();
    b.push(0);
    let total = b.len() as u32;
    b[12..16].copy_from_slice(&total.to_le_bytes());
    assert_eq!(parse(&b), Err(Error::Trailing));
}

#[test]
fn refuses_a_wrong_layout_hash() {
    let b = blob(&[record(hash_of(&FIELDS) ^ 1, &FIELDS)], &[]);
    assert_eq!(parse(&b), Err(Error::LayoutHash(0)));
}

#[test]
fn refuses_bad_rows() {
    let rec = record(hash_of(&FIELDS), &FIELDS);
    let check = |nodes: &[Vec<u8>]| parse(&blob(std::slice::from_ref(&rec), nodes));

    assert_eq!(
        check(&[value(3, KIND_INTEGER, "x", 0, 1, &[])]),
        Err(Error::Parent(3))
    );
    assert_eq!(
        check(&[value(NONE, 9, "x", 0, 1, &[])]),
        Err(Error::Kind(9))
    );
    assert_eq!(
        check(&[value(NONE, KIND_INTEGER, "x", 5, 1, &[])]),
        Err(Error::Field(5))
    );
    assert_eq!(
        check(&[value(NONE, KIND_INTEGER, "x", 0, 0, &[])]),
        Err(Error::Range)
    );
    assert_eq!(
        check(&[value(NONE, KIND_CHOICE, "mode", 1, 1, &["$msa"])]),
        Err(Error::Options)
    );
    assert_eq!(
        check(&[value(NONE, KIND_CHECKBOX, "level", 0, 1, &[])]),
        Err(Error::Range)
    );
    assert_eq!(
        check(&[
            group(NONE, "g", 2),
            value(0, KIND_CHECKBOX, "on", NONE, 1, &[]),
        ]),
        Err(Error::Switch(2))
    );

    let mut flagged = group(NONE, "g", NONE);
    flagged[3] = 0x40;
    assert_eq!(check(&[flagged]), Err(Error::Flags(0x40)));

    let mut nested = vec![group(NONE, "g0", NONE)];
    for i in 1..9 {
        nested.push(group((i - 1) as u16, &format!("g{i}"), NONE));
    }
    assert_eq!(check(&nested), Err(Error::Depth));
}

#[test]
fn refuses_duplicate_keys_and_bad_ranges() {
    let dup = [("Level", 5, 1, 9), ("level", 0, 0, 1)];
    assert_eq!(
        parse(&blob(&[record(hash_of(&dup), &dup)], &[])),
        Err(Error::DuplicateKey)
    );

    let bad_range = [("Level", 10, 1, 9)];
    assert_eq!(
        parse(&blob(&[record(hash_of(&bad_range), &bad_range)], &[])),
        Err(Error::Range)
    );

    let mut b = sample();
    b[16] = 4;
    assert_eq!(parse(&b), Err(Error::Game(4)));

    let mut b = sample();
    b[17] = 3;
    assert_eq!(parse(&b), Err(Error::Scope(3)));
}

#[test]
fn errors_say_what_is_wrong() {
    assert_eq!(
        Error::Format(2).to_string(),
        "settings manifest: format 2 (newer than this reader)"
    );
    assert_eq!(
        Error::Depth.to_string(),
        "settings manifest: groups nested deeper than 8"
    );
}
