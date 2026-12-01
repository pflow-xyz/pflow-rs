//! The shared conformance vectors: `testdata/conformance.json`, committed
//! byte for byte in go-pflow's `cel/testdata/` too, where
//! `cel/conformance_test.go` pins the same sha256 and runs the same checks
//! with cel-go.

use pflow_cel::{
    action_access_cel, action_guard_cel, initial_marking, validate_firing, Bindings, Marking, Net,
};
use serde_json::Value;
use sha2::{Digest, Sha256};

/// The sha256 of `testdata/conformance.json`. go-pflow's
/// `cel/conformance_test.go` pins the same value: change the file in one
/// repo and both tests fail until the copies, and both pins, agree again.
const CONFORMANCE_SHA256: &str = "fc1d22bcbb51fc06a595ab0e7a4ae7cfcfad1f91cab136bed9242dbab7d01418";

fn load() -> (Vec<u8>, Value) {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/testdata/conformance.json");
    let bytes = std::fs::read(path).expect("read conformance.json");
    let doc = serde_json::from_slice(&bytes).expect("parse conformance.json");
    (bytes, doc)
}

fn net(doc: &Value, name: &str) -> Net {
    serde_json::from_value(doc["nets"][name].clone()).unwrap_or_else(|e| panic!("net {name}: {e}"))
}

fn object(v: &Value) -> Marking {
    serde_json::from_value(v.clone()).expect("an object")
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

#[test]
fn guards_translate_byte_for_byte() {
    let (_, doc) = load();
    let guards = doc["guards"].as_array().unwrap();
    assert!(guards.len() > 150, "too few guards: {}", guards.len());
    for g in guards {
        let n = net(&doc, g["net"].as_str().unwrap());
        let t = g["transition"].as_str().unwrap();
        assert_eq!(
            g["transition_id"],
            format!("{}#transition:{t}", g["net"].as_str().unwrap())
        );
        if g.get("guard").is_some() {
            let got = action_guard_cel(&n.schema, t);
            match (g.get("cel"), got) {
                (Some(want), Ok(Some(text))) => {
                    assert_eq!(text, want.as_str().unwrap(), "{} {t}", g["net"])
                }
                (None, Err(_)) => assert_eq!(g["error"], "guard_untranslatable"),
                (want, got) => panic!("{} {t}: want {want:?}, got {got:?}", g["net"]),
            }
        }
        let access = action_access_cel(&n.schema, t).unwrap();
        assert_eq!(
            access.as_deref(),
            g.get("access_cel").and_then(|v| v.as_str()),
            "{} {t}",
            g["net"]
        );
    }
}

#[test]
fn initial_markings() {
    let (_, doc) = load();
    for m in doc["initial_markings"].as_array().unwrap() {
        let n = net(&doc, m["net"].as_str().unwrap());
        assert_eq!(
            initial_marking(&n).unwrap(),
            object(&m["marking"]),
            "{}",
            m["net"]
        );
    }
}

#[test]
fn firings() {
    let (_, doc) = load();
    let mut failures = Vec::new();
    let firings = doc["firings"].as_array().unwrap();
    for x in firings {
        let name = x["name"].as_str().unwrap();
        let n = net(&doc, x["net"].as_str().unwrap());
        let bindings: Bindings = object(&x["bindings"]);
        let got = validate_firing(
            &n,
            &object(&x["marking_in"]),
            x["transition"].as_str().unwrap(),
            &bindings,
            &object(&x["marking_out"]),
        );
        let e = &x["expect"];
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

/// The ERC nets in the file are `erc::all()` (go-pflow's `examples/erc` and
/// bitwrap-io's `erc/`, frozen) and every canonical standard,
/// `standards::all()` instantiated with the walk's genesis arguments: the
/// shared schemas, not retypings of them.
#[test]
fn erc_nets_are_the_shared_schemas() {
    let (_, doc) = load();
    assert_eq!(doc["version"], 3);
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
