//! `pflow_tokenmodel::Runtime` as an implementation of pflow-cel's
//! conformance vectors (`crates/pflow-cel/testdata/conformance.json`, the
//! file go-pflow's `cel` package is held to as well): every firing gets the
//! same verdict, at the same place, naming the same custom error, from the
//! Runtime's native guard evaluator, and a valid firing's output marking is
//! the vector's.

use pflow_tokenmodel::firing::{self, Bindings, Marking, Net};
use pflow_tokenmodel::Runtime;
use serde_json::Value;

fn load() -> Value {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../pflow-cel/testdata/conformance.json"
    );
    serde_json::from_slice(&std::fs::read(path).expect("read conformance.json")).unwrap()
}

/// The sha256 of the conformance vectors (v3) this Runtime is held to,
/// pinned as pflow-cel's `tests/conformance.rs`, pflow-solidity's
/// `vectors::CONFORMANCE_SHA256` and go-pflow's `cel/conformance_test.go`
/// pin it.
const CONFORMANCE_SHA256: &str = "aa494f68b828f147e2656c891dc6ba33699388a3fe45d3aeb81ad39cca4273a4";

#[test]
fn checksum_is_pinned() {
    use sha2::{Digest, Sha256};
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../pflow-cel/testdata/conformance.json"
    );
    let bytes = std::fs::read(path).expect("read conformance.json");
    assert_eq!(hex::encode(Sha256::digest(&bytes)), CONFORMANCE_SHA256);
}

fn object<T: serde::de::DeserializeOwned>(v: &Value) -> T {
    serde_json::from_value(v.clone()).expect("an object")
}

#[test]
fn runtime_passes_every_conformance_vector() {
    let doc = load();
    let firings = doc["firings"].as_array().unwrap();
    let mut failures = Vec::new();
    for x in firings {
        let name = x["name"].as_str().unwrap();
        let net: Net = object(&doc["nets"][x["net"].as_str().unwrap()]);
        let bindings: Bindings = object(&x["bindings"]);
        let transition = x["transition"].as_str().unwrap();
        let m_in: Marking = object(&x["marking_in"]);
        let m_out: Marking = object(&x["marking_out"]);
        let e = &x["expect"];

        // The firing core with the native evaluator: the full verdict.
        let got =
            firing::validate_firing(&net, &m_in, transition, &bindings, &m_out, &firing::Native);
        let ok = match (&got, e["valid"].as_bool().unwrap()) {
            (Ok(()), true) => true,
            (Err(v), false) => {
                v.kind.as_str() == e["violation"]
                    && v.at == e["at"].as_str().unwrap_or("")
                    && v.error == e["error"].as_str().unwrap_or("")
            }
            _ => false,
        };
        if !ok {
            failures.push(format!("{name}: want {e}, got {got:?}"));
            continue;
        }

        // The Runtime itself, loaded with marking_in: a well-formed input
        // fires to marking_out, or is refused and left unchanged.
        if firing::check_marking(&net.schema, &m_in, "in").is_err()
            || firing::check_marking(&net.schema, &m_out, "out").is_err()
        {
            continue;
        }
        let mut rt = Runtime::new(net.schema.clone());
        rt.capacity = net.capacity.clone();
        rt.set_marking_json(&m_in);
        let before = rt.marking_json();
        match (
            rt.fire(transition, &bindings),
            e["valid"].as_bool().unwrap(),
        ) {
            (Ok(()), true) => {
                if rt.marking_json() != firing::canonical(&net.schema, &m_out) {
                    failures.push(format!("{name}: Runtime fired to {:?}", rt.marking_json()));
                }
            }
            (Err(_), _) if e["violation"] == "marking_mismatch" => failures.push(format!(
                "{name}: Runtime refused a firing whose only fault is the claimed output"
            )),
            (Err(_), false) => assert_eq!(rt.marking_json(), before, "{name}: refused but changed"),
            (Ok(()), false) if e["violation"] == "marking_mismatch" => {}
            (r, _) => failures.push(format!("{name}: Runtime {r:?}, want {e}")),
        }
    }
    assert!(
        failures.is_empty(),
        "{} of {} vectors failed:\n{}",
        failures.len(),
        firings.len(),
        failures.join("\n")
    );
}
