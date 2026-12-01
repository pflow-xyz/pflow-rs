//! Every schema in `pflow_tokenmodel::erc` is the Go schema it was ported
//! from: equal, field for field, to the JSON go-pflow / bitwrap-io marshal
//! (`tests/fixtures/erc/<origin>/<Name>.schema.json`, written by
//! `scripts/erc-goldens.sh` and pinned in `erc-goldens.lock`).
//!
//! The Go JSON is read into a Rust `Schema` and both sides are compared as
//! Rust re-serializes them, so fields the Rust schema has no place for
//! (bitwrap's `merkle_depth`, `roles`, `zk_ops`) drop out on both sides alike
//! and an explicit `"kind": "data"` equals an absent one.

use std::path::PathBuf;

use pflow_tokenmodel::{erc, Schema};

fn fixture(origin: &str, name: &str) -> Schema {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/erc")
        .join(origin)
        .join(format!("{name}.schema.json"));
    let text = std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

#[test]
fn every_erc_schema_equals_its_go_source() {
    let all = erc::all();
    assert_eq!(all.len(), 10);
    for (origin, name, schema) in all {
        let go = fixture(origin, name);
        assert_eq!(
            serde_json::to_value(&schema).unwrap(),
            serde_json::to_value(&go).unwrap(),
            "{origin}/{name} differs from its Go schema JSON"
        );
    }
}

#[test]
fn every_erc_guard_parses() {
    for (origin, name, schema) in erc::all() {
        for a in &schema.actions {
            pflow_tokenmodel::guard::compile(&a.guard)
                .unwrap_or_else(|e| panic!("{origin}/{name}.{}: {e}", a.id));
        }
    }
}
