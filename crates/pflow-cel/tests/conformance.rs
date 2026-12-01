//! The shared conformance vectors: `testdata/conformance.json`, committed
//! byte for byte in go-pflow's `cel/testdata/` too, where
//! `cel/conformance_test.go` pins the same sha256 and runs the same checks
//! with cel-go.
//!
//! This file holds the whole file to its pin and its nets to the shared
//! schemas; the vectors themselves run in `conformance_vectors.rs`, which
//! Bazel also runs once per net on that net's slice (docs/bazel.md), so a
//! new pin here does not re-run those.

use serde_json::Value;
use sha2::{Digest, Sha256};

/// The sha256 of `testdata/conformance.json`. go-pflow's
/// `cel/conformance_test.go` pins the same value: change the file in one
/// repo and both tests fail until the copies, and both pins, agree again.
const CONFORMANCE_SHA256: &str = "f98e566d9595e7a8d631c5a49a31dd207d73aa6df882a226ff4e415339cfde47";

fn load() -> (Vec<u8>, Value) {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/testdata/conformance.json");
    let bytes = std::fs::read(path).expect("read conformance.json");
    let doc = serde_json::from_slice(&bytes).expect("parse conformance.json");
    (bytes, doc)
}

#[test]
fn checksum_is_pinned() {
    let (bytes, _) = load();
    let got = hex::encode(Sha256::digest(&bytes));
    assert_eq!(
        got, CONFORMANCE_SHA256,
        "conformance.json changed: update the pin here and in go-pflow"
    );
}

/// The ERC nets in the file are `erc::all()` (go-pflow's `examples/erc` and
/// bitwrap-io's `erc/`, frozen) and every canonical standard,
/// `standards::all()` instantiated with the walk's genesis arguments: the
/// shared schemas, not retypings of them.
#[test]
fn erc_nets_are_the_shared_schemas() {
    let (_, doc) = load();
    assert_eq!(doc["version"], 6);
    for (origin, name, schema) in pflow_tokenmodel::erc::all() {
        let key = format!("{origin}/{name}");
        assert_eq!(
            doc["nets"][&key]["schema"],
            serde_json::to_value(&schema).unwrap(),
            "{key}"
        );
    }
    use pflow_tokenmodel::standards::{self, walk};
    for s in standards::all() {
        let schema = s.schema.instantiate(&walk::genesis_args()).unwrap();
        assert_eq!(
            doc["nets"][&s.id]["schema"],
            serde_json::to_value(&schema).unwrap(),
            "{}",
            s.id
        );
        // Every transition of every standard has a vector.
        for a in &schema.actions {
            let id = format!("{}#transition:{}", s.id, a.id);
            assert!(
                doc["firings"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|f| f["transition_id"] == id && f["expect"]["valid"] == true),
                "no valid vector for {id}"
            );
        }
    }
}

/// B7: no `pflow/*` vector makes a callback's receiver (the declared
/// binding's `receiver`, `to` or `spender`) its caller, so a backend whose
/// receiver is a program that cannot sign can run every one.
#[test]
fn callback_receivers_are_not_the_caller() {
    let (_, doc) = load();
    let mut n = 0;
    for f in doc["firings"].as_array().unwrap() {
        let net = f["net"].as_str().unwrap();
        if !net.starts_with("pflow/") {
            continue;
        }
        let actions = doc["nets"][net]["schema"]["actions"].as_array().unwrap();
        let a = actions.iter().find(|a| a["id"] == f["transition"]).unwrap();
        for d in a["bindings"].as_array().into_iter().flatten() {
            if d["source"] != "callback" {
                continue;
            }
            let r = d["receiver"].as_str().expect("a callback binding names its receiver");
            let b = &f["bindings"];
            if !b[r].is_null() {
                assert_ne!(b[r], b["caller"], "{}: receiver {r} is the caller", f["name"]);
                n += 1;
            }
        }
    }
    assert!(n > 50, "{n}");
}

/// B9: every class a vector carries is one the file describes.
#[test]
fn not_a_call_classes_are_the_vocabulary() {
    let (_, doc) = load();
    let classes = doc["not_a_call_classes"].as_object().unwrap();
    for name in [
        "missing_binding",
        "zero_caller",
        "malformed_marking",
        "timestamp_range",
        "field_omitted",
        "negative_uint",
    ] {
        assert!(classes.contains_key(name), "{name}");
    }
    assert_eq!(classes.len(), 6);
    for f in doc["firings"].as_array().unwrap() {
        for c in f["not_a_call"].as_array().into_iter().flatten() {
            assert!(classes.contains_key(c.as_str().unwrap()), "{}: {c}", f["name"]);
        }
    }
}

/// v5 (E7): the receiver's clause and another failure at once name the
/// net's first failing clause: the hook's over a clause after it
/// (ERC-4907/5192 `safeTransferFrom` clause 6) and over the effect (a
/// short ERC-1155 batch), a clause before it over the hook's.
#[test]
fn receiver_refusals_name_the_first_failing_clause() {
    let (_, doc) = load();
    let firings = doc["firings"].as_array().unwrap();
    let error = |name: &str| -> String {
        let f = firings
            .iter()
            .find(|f| f["name"] == name)
            .unwrap_or_else(|| panic!("no vector {name}"));
        f["expect"]["error"].as_str().unwrap_or("").to_string()
    };
    for n in ["ERC4907", "ERC5192"] {
        assert_eq!(
            error(&format!("{n}/safeTransferFrom/receiver-refuses-clause-6")),
            "ERC721InvalidReceiver"
        );
        assert_eq!(
            error(&format!("{n}/safeTransferFrom/receiver-refuses-clause-4")),
            "ERC721IncorrectOwner"
        );
    }
    assert_eq!(
        error("ERC1155/safeBatchTransferFrom/receiver-refuses-effect"),
        "ERC1155InvalidReceiver"
    );
    assert_eq!(
        error("Combined/tokenSafeBatchTransferFrom/receiver-refuses-effect"),
        "ERC1155InvalidReceiver"
    );
    let accepts = firings
        .iter()
        .find(|f| f["name"] == "ERC1155/safeBatchTransferFrom/receiver-accepts-effect")
        .unwrap();
    assert_eq!(accepts["expect"]["violation"], "underflow");
}
