//! The cross-language contract: every vector in
//! `tests/fixtures/record-vectors.json` (a byte-for-byte copy of the spec's
//! vectors, shared with go-pflow and pflow-xyz). A refusal must name the
//! vector's `error` field; anything else must normalise to `normalized`
//! exactly and give exactly `signingPayload`.

use pflow_lineage::{from_value, parse, signing_payload, DEFAULT_SIGNED_FIELDS};
use serde_json::Value;

fn vectors() -> Value {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/record-vectors.json"
    );
    let text = std::fs::read_to_string(path).expect("record-vectors.json");
    serde_json::from_str(&text).expect("record-vectors.json is JSON")
}

#[test]
fn vector_file_is_version_1_with_the_default_signed_fields() {
    let v = vectors();
    assert_eq!(v["version"], 1);
    let defaults: Vec<&str> = v["defaultSignedFields"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f.as_str().unwrap())
        .collect();
    assert_eq!(defaults, DEFAULT_SIGNED_FIELDS);
}

#[test]
fn every_vector() {
    let v = vectors();
    let list = v["vectors"].as_array().unwrap();
    assert_eq!(list.len(), 29, "the v1 vector set has 29 vectors");
    let (mut refused, mut accepted) = (0, 0);
    for vec in list {
        let name = vec["name"].as_str().unwrap();
        let input = serde_json::to_string(&vec["input"]).unwrap();
        let got = parse(&input);
        if let Some(field) = vec.get("error") {
            let err = match got {
                Ok(r) => panic!("{name}: accepted, want refusal on {field}: {:?}", r),
                Err(e) => e,
            };
            assert_eq!(err.field, field.as_str().unwrap(), "{name}: {err}");
            refused += 1;
            continue;
        }
        let record = got.unwrap_or_else(|e| panic!("{name}: refused: {e}"));
        assert_eq!(record.to_value(), vec["normalized"], "{name}: normalized");
        assert_eq!(
            signing_payload(&record),
            vec["signingPayload"].as_str().unwrap(),
            "{name}: signingPayload"
        );
        // Normalising is idempotent: the written record reads back the same.
        let again = from_value(vec["normalized"].clone())
            .unwrap_or_else(|e| panic!("{name}: normalized refused: {e}"));
        assert_eq!(again, record, "{name}: re-read");
        accepted += 1;
    }
    assert_eq!((accepted, refused), (10, 19));
}
