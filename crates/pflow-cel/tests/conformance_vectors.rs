//! The conformance vectors themselves: every guard's CEL text, every
//! initial marking and every firing, against pflow-cel.
//!
//! By default the whole `testdata/conformance.json` (cargo runs that).
//! With `CEL_CONFORMANCE_VECTORS` set, the file it names instead, and with
//! `CEL_CONFORMANCE_NET` too, one net's slice of it: Bazel's
//! `//backends/cel:<Name>_conformance` runs this binary once per net, each on
//! its own slice (`examples/conformance_split.rs`), so editing one net's
//! vectors re-runs one target. The whole file's sha256 pin is in
//! `conformance.rs`, not here, so a new pin changes no slice's test.

use pflow_cel::{
    action_access_cel, action_guard_cel, initial_marking, validate_firing, Bindings, Marking, Net,
};
use serde_json::Value;

/// The vectors, and whether they are the whole file (no
/// `CEL_CONFORMANCE_NET`: one net's slice names its net).
fn load() -> (Value, bool) {
    let path = match std::env::var("CEL_CONFORMANCE_VECTORS") {
        Ok(p) if !p.is_empty() => p,
        _ => concat!(env!("CARGO_MANIFEST_DIR"), "/testdata/conformance.json").to_string(),
    };
    let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("read {path}: {e}"));
    let doc: Value = serde_json::from_slice(&bytes).unwrap_or_else(|e| panic!("parse {path}: {e}"));
    match std::env::var("CEL_CONFORMANCE_NET") {
        Ok(net) => {
            let nets: Vec<&String> = doc["nets"].as_object().expect("nets").keys().collect();
            assert_eq!(nets, [&net], "{path} is not the slice for {net}");
            (doc, false)
        }
        Err(_) => (doc, true),
    }
}

fn net(doc: &Value, name: &str) -> Net {
    serde_json::from_value(doc["nets"][name].clone()).unwrap_or_else(|e| panic!("net {name}: {e}"))
}

fn object(v: &Value) -> Marking {
    serde_json::from_value(v.clone()).expect("an object")
}

#[test]
fn guards_translate_byte_for_byte() {
    let (doc, whole) = load();
    let guards = doc["guards"].as_array().unwrap();
    if whole {
        assert!(guards.len() > 150, "too few guards: {}", guards.len());
    }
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
    let (doc, _) = load();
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
    let (doc, _) = load();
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

/// Conformance v6, on CEL: every trace step, proposed to pflow-cel from the
/// marking before it, comes to what the net says (the marking after it, or
/// the same violation at the same place with the same custom error).
#[test]
fn traces() {
    let (doc, whole) = load();
    let traces = doc["traces"].as_array().expect("traces");
    if whole {
        assert!(traces.len() > 100, "too few traces: {}", traces.len());
    }
    for t in traces {
        let name = t["name"].as_str().unwrap();
        let n = net(&doc, t["net"].as_str().unwrap());
        let mut m: Marking = object(&t["initial"]);
        for (i, s) in t["steps"].as_array().unwrap().iter().enumerate() {
            let at = format!("{name} step {i} {}", s["transition"]);
            let b: Bindings = object(&s["bindings"]);
            let got = pflow_cel::propose_firing(&n, &m, s["transition"].as_str().unwrap(), &b);
            let e = &s["expect"];
            match (got, e["valid"].as_bool().unwrap()) {
                (Ok(out), true) => {
                    let want: Marking = object(&s["marking"]);
                    assert_eq!(out, pflow_tokenmodel::firing::canonical(&n.schema, &want), "{at}");
                    m = out;
                }
                (Err(v), false) => {
                    assert_eq!(v.kind.as_str(), e["violation"], "{at}: {v}");
                    assert_eq!(v.at, e["at"].as_str().unwrap_or(""), "{at}");
                    assert_eq!(v.error, e["error"].as_str().unwrap_or(""), "{at}");
                }
                (got, _) => panic!("{at}: want {e}, got {got:?}"),
            }
        }
    }
}
