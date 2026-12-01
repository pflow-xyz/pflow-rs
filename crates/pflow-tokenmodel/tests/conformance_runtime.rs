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
const CONFORMANCE_SHA256: &str = "6b276b4b42dba30fae6e6e90dd75993dd3f214cbb8acec53c393c327a7d52f8d";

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

/// What a trace step expects, as a firing's `expect` object.
fn step_matches(e: &Value, got: &Result<(), firing::Violation>) -> bool {
    match (got, e["valid"].as_bool().unwrap()) {
        (Ok(()), true) => true,
        (Err(v), false) => {
            v.kind.as_str() == e["violation"]
                && v.at == e["at"].as_str().unwrap_or("")
                && v.error == e["error"].as_str().unwrap_or("")
        }
        _ => false,
    }
}

/// Conformance v6: the net is the oracle. Every trace starts at the net's
/// genesis marking and fires its steps in order on the Runtime: after a
/// valid step the marking is the step's; a refused step names the same
/// violation, at the same place, with the same custom error, and changes
/// nothing; and after every step every P-invariant the file carries for the
/// net holds, evaluated on the Runtime's own marking.
#[test]
fn runtime_replays_every_trace() {
    use pflow_tokenmodel::invariants::{self, Invariant, Term};
    let doc = load();
    let mut inv_by_net: std::collections::BTreeMap<String, Vec<Invariant>> = Default::default();
    for i in doc["invariants"].as_array().expect("invariants") {
        let terms = i["terms"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| Term {
                place: t["place"].as_str().unwrap().to_string(),
                weight: t["weight"].as_i64().unwrap(),
                count: t["agg"] == "count",
            })
            .collect();
        inv_by_net.entry(i["net"].as_str().unwrap().to_string()).or_default().push(Invariant {
            id: i["id"].as_str().unwrap().to_string(),
            terms,
            total: i["total"].as_i64().unwrap().into(),
        });
    }
    let traces = doc["traces"].as_array().expect("traces");
    assert!(traces.len() > 100, "too few traces: {}", traces.len());
    let (mut steps, mut refused) = (0usize, 0usize);
    for t in traces {
        let name = t["name"].as_str().unwrap();
        let key = t["net"].as_str().unwrap();
        let net: Net = object(&doc["nets"][key]);
        let invs = inv_by_net.get(key).cloned().unwrap_or_default();
        let mut rt = Runtime::new(net.schema.clone());
        rt.capacity = net.capacity.clone();
        let initial: Marking = object(&t["initial"]);
        rt.set_marking_json(&initial);
        assert_eq!(rt.marking_json(), firing::canonical(&net.schema, &initial), "{name}: initial");
        for inv in &invs {
            assert!(invariants::holds(inv, &rt.marking_json()), "{name}: {} at genesis", inv.display());
        }
        for (i, s) in t["steps"].as_array().unwrap().iter().enumerate() {
            let at = format!("{name} step {i} {}", s["transition"]);
            let before = rt.marking_json();
            let b: Bindings = object(&s["bindings"]);
            let got = rt.fire(s["transition"].as_str().unwrap(), &b);
            assert!(step_matches(&s["expect"], &got), "{at}: want {}, got {got:?}", s["expect"]);
            if got.is_ok() {
                let want: Marking = object(&s["marking"]);
                assert_eq!(rt.marking_json(), firing::canonical(&net.schema, &want), "{at}: marking");
            } else {
                refused += 1;
                assert_eq!(rt.marking_json(), before, "{at}: refused but changed");
            }
            for inv in &invs {
                assert!(invariants::holds(inv, &rt.marking_json()), "{at}: {} broken", inv.display());
            }
            steps += 1;
        }
    }
    eprintln!("{} traces, {steps} steps ({refused} refused), {} invariants", traces.len(), doc["invariants"].as_array().unwrap().len());
}
