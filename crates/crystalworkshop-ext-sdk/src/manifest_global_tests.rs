//! Decoder tests for global records (scope 2) over hand-built bytes, and
//! the codec a mod manager uses on a global region.
use super::*;

fn s(text: &str) -> Vec<u8> {
    let mut v = (text.len() as u16).to_le_bytes().to_vec();
    v.extend(text.as_bytes());
    v
}

/// The fields of the sample record: `(key, default, min, max)`.
const FIELDS: [(&str, i64, i64, i64); 3] = [
    ("Enabled", 0, 0, 1),
    ("Offset", 0, -30, 60),
    ("Threshold", 10100, 0, 2147483647),
];

/// The packed defaults `[0, 0, 10100]`.
const DEFAULTS: [u8; 6] = [0x01, 0x3C, 0x74, 0x27, 0x00, 0x00];

/// A text tail: section 0, key `Note`, value `x`.
const TAIL: [u8; 9] = [0, 4, 1, 0, b'N', b'o', b't', b'e', b'x'];

fn specs() -> Vec<FieldSpec> {
    FIELDS
        .iter()
        .map(|(key, default, min, max)| FieldSpec {
            key: key.to_string(),
            default: *default,
            min: *min,
            max: *max,
        })
        .collect()
}

/// A record of [`FIELDS`] at version 1 with flag default 0, then the
/// global trailer `schema` and `encoding`.
fn record(unit: &str, role: u8, schema: u32, encoding: u8) -> Vec<u8> {
    let mut v = s(unit);
    v.extend([1, role, 0]);
    v.extend(layout_hash(1, &specs()).to_le_bytes());
    v.extend((FIELDS.len() as u16).to_le_bytes());
    for (key, default, min, max) in FIELDS {
        v.extend(s(key));
        v.extend(default.to_le_bytes());
        v.extend(min.to_le_bytes());
        v.extend(max.to_le_bytes());
    }
    v.extend(schema.to_le_bytes());
    v.push(encoding);
    v
}

/// A top-level integer row `offset` over field 1 of record 0.
fn offset_row() -> Vec<u8> {
    let mut v = NONE.to_le_bytes().to_vec();
    v.extend([KIND_INTEGER, 0]);
    v.extend(s("offset"));
    v.extend(s("$md000000000002"));
    v.extend(s(""));
    v.extend(s(""));
    v.extend(s(""));
    v.push(0);
    v.extend(1i64.to_le_bytes());
    v.push(0);
    v.extend(1u16.to_le_bytes());
    v.extend(0u16.to_le_bytes());
    v
}

fn blob(scope: u8, records: &[Vec<u8>], nodes: &[Vec<u8>]) -> Vec<u8> {
    let mut body = vec![1, scope];
    body.extend(s("test-global"));
    body.extend(s("example.global"));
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

fn sample() -> Vec<u8> {
    blob(
        SCOPE_GLOBAL,
        &[record("example.global", ROLE_NONE, 2, ENCODING_PACKED)],
        &[offset_row()],
    )
}

fn global_record() -> Record {
    parse(&sample()).unwrap().0.records.remove(0)
}

#[test]
fn parses_a_global_record() {
    let raw = sample();
    let (m, used) = parse(&raw).unwrap();
    assert_eq!(used, raw.len());
    assert_eq!(m.scope, SCOPE_GLOBAL);
    let r = &m.records[0];
    assert_eq!(r.unit, "example.global");
    assert_eq!((r.flag_role, r.flag_default), (ROLE_NONE, false));
    assert_eq!(
        r.global,
        Some(GlobalRecord {
            schema: 2,
            encoding: ENCODING_PACKED,
        })
    );
    assert_eq!(r.region_id(), Some("example.global".to_string()));
    assert_eq!(r.layout().schema, 2);
    assert_eq!(r.fields[1].min, -30);
    assert_eq!(m.nodes[0].value.as_ref().unwrap().field, Some(1));
}

#[test]
fn every_truncation_of_a_global_manifest_is_refused() {
    let raw = sample();
    for n in 0..raw.len() {
        assert!(parse(&raw[..n]).is_err(), "expected an error at {n}");
    }
}

#[test]
fn a_global_manifest_without_records_is_refused() {
    assert_eq!(
        parse(&blob(SCOPE_GLOBAL, &[], &[])),
        Err(Error::Scope(SCOPE_GLOBAL))
    );
}

#[test]
fn a_global_record_with_a_flag_role_is_refused() {
    let rec = record("example.global", ROLE_SETTING, 2, ENCODING_PACKED);
    assert_eq!(
        parse(&blob(SCOPE_GLOBAL, &[rec], &[])),
        Err(Error::Scope(SCOPE_GLOBAL))
    );
}

#[test]
fn a_global_record_with_schema_0_is_refused() {
    let rec = record("example.global", ROLE_NONE, 0, ENCODING_PACKED);
    assert_eq!(parse(&blob(SCOPE_GLOBAL, &[rec], &[])), Err(Error::Range));
}

#[test]
fn a_global_record_with_another_encoding_is_refused() {
    for encoding in [0, 2, 255] {
        let rec = record("example.global", ROLE_NONE, 2, encoding);
        assert_eq!(
            parse(&blob(SCOPE_GLOBAL, &[rec], &[])),
            Err(Error::Range),
            "encoding {encoding}"
        );
    }
}

#[test]
fn a_global_record_with_an_invalid_region_id_is_refused() {
    let long = "a".repeat(65);
    for unit in ["bad id", "bad/id", long.as_str()] {
        let rec = record(unit, ROLE_NONE, 2, ENCODING_PACKED);
        assert_eq!(
            parse(&blob(SCOPE_GLOBAL, &[rec], &[])),
            Err(Error::Range),
            "{unit}"
        );
    }
}

#[test]
fn an_unknown_scope_is_refused() {
    let rec = record("example.global", ROLE_NONE, 2, ENCODING_PACKED);
    assert_eq!(parse(&blob(4, &[rec], &[])), Err(Error::Scope(4)));
}

#[test]
fn global_values_decode_the_packed_fields() {
    let r = global_record();
    assert_eq!(r.global_values(&DEFAULTS), Some(vec![0, 0, 10100]));
    let mut tailed = DEFAULTS.to_vec();
    tailed.extend(TAIL);
    assert_eq!(r.global_values(&tailed), Some(vec![0, 0, 10100]));
    let mut other_version = DEFAULTS;
    other_version[0] = 2;
    assert_eq!(r.global_values(&other_version), None);
    assert_eq!(r.global_values(&DEFAULTS[..2]), None);
}

#[test]
fn global_bytes_rewrite_the_fields_and_keep_the_tail() {
    let r = global_record();
    let mut old = DEFAULTS.to_vec();
    old.extend(TAIL);
    let mut expected = vec![0x01, 0x01, 0xFF, 0xFF, 0xFF, 0x7F];
    expected.extend(TAIL);
    let new = r.global_bytes(&old, &[1, -30, 2147483647]).unwrap();
    assert_eq!(new, expected);
    assert_eq!(r.global_values(&new), Some(vec![1, -30, 2147483647]));
    assert_eq!(
        r.global_bytes(&DEFAULTS, &[0, 0, 10100]),
        Some(DEFAULTS.to_vec())
    );
    assert_eq!(r.global_bytes(&old, &[0, 61, 0]), None);
    assert_eq!(r.global_bytes(&old, &[0, 0]), None);
    assert_eq!(r.global_bytes(&[2], &[0, 0, 10100]), None);
}

#[test]
fn per_save_records_have_no_global_codec() {
    let per_save = Record {
        global: None,
        ..global_record()
    };
    assert_eq!(
        per_save.region_id(),
        Some("example.global.per_save".to_string())
    );
    assert_eq!(per_save.layout().schema, 1);
    assert_eq!(per_save.global_values(&DEFAULTS), None);
    assert_eq!(per_save.global_bytes(&DEFAULTS, &[0, 0, 10100]), None);
    let raw_encoding = Record {
        global: Some(GlobalRecord {
            schema: 2,
            encoding: 2,
        }),
        ..global_record()
    };
    assert_eq!(raw_encoding.global_values(&DEFAULTS), None);
}
