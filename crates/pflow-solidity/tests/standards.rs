//! The canonical standards as Solidity: every one emits, the conformance
//! vectors it is held to are the pinned v2 set, the vectors the contract
//! cannot agree with are exactly the listed ones, and (with forge on PATH)
//! the whole Foundry project passes: every standard's conformance tests and
//! the OpenZeppelin differential. `PFLOW_SOLIDITY_REQUIRE_FORGE=1` (CI)
//! makes a missing forge a failure.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::process::Command;

use pflow_solidity::standard::{self, differential, vectors};
use sha2::{Digest, Sha256};

#[test]
fn every_standard_emits() {
    let all = standard::emit_all();
    assert_eq!(all.len(), 14);
    for (s, c) in all {
        let c = c.unwrap_or_else(|e| panic!("{}: {e}", s.id));
        assert_eq!(c.plans.len(), s.schema.actions.len(), "{}", s.id);
        assert!(c.source.contains(&format!("contract {} {{", s.name())));
        // No ownership surface the net does not state.
        if s.schema.state_by_id("owner").is_none() {
            assert!(
                !c.source.contains("onlyOwner") && !c.source.contains("transferOwnership"),
                "{}",
                s.id
            );
        }
        // Every declared event is declared under its own name and signature.
        for e in &s.schema.events {
            let types: Vec<&str> = e.parameters.iter().map(|p| p.typ.as_str()).collect();
            assert_eq!(
                e.signature,
                format!("{}({})", e.id, types.join(",")),
                "{}",
                s.id
            );
            assert!(
                c.source.contains(&format!("event {}(", e.id)),
                "{}: {}",
                s.id,
                e.id
            );
        }
        // Every action with an event emits it.
        for a in &s.schema.actions {
            if !a.event_id.is_empty() {
                let f = c
                    .source
                    .split(&format!("function _pflow_{}(", a.id))
                    .nth(1)
                    .unwrap();
                let body = f.split("\n    }\n").next().unwrap();
                assert!(
                    body.contains(&format!("emit {}(", a.event_id)),
                    "{}: {}",
                    s.id,
                    a.id
                );
            }
        }
    }
}

#[test]
fn the_vectors_are_conformance_v5() {
    let got = hex::encode(Sha256::digest(vectors::CONFORMANCE_JSON.as_bytes()));
    assert_eq!(got, vectors::CONFORMANCE_SHA256);
    let doc: serde_json::Value = serde_json::from_str(vectors::CONFORMANCE_JSON).unwrap();
    assert_eq!(doc["version"], 5);
    assert_eq!(doc["firings"].as_array().unwrap().len(), 666);
}

#[test]
fn disagreements_are_exactly_the_known_ones() {
    let mut disagree = BTreeSet::new();
    let mut inapplicable = 0;
    let mut total = 0;
    for (s, c) in standard::emit_all() {
        let c = c.unwrap();
        for v in vectors::plan_all(&c) {
            total += 1;
            match &v.class {
                vectors::Class::Agree => {}
                vectors::Class::KnownDisagreement(_) => {
                    disagree.insert(v.name.clone());
                }
                vectors::Class::Inapplicable(class) => {
                    assert_eq!(class, "missing_binding", "{}: {}", s.id, v.name);
                    assert_eq!(v.expect, "missing_binding", "{}: {}", s.id, v.name);
                    inapplicable += 1;
                }
            }
        }
    }
    let known: BTreeSet<String> = vectors::KNOWN_DISAGREEMENTS
        .iter()
        .map(|(n, _)| n.to_string())
        .collect();
    assert_eq!(
        disagree, known,
        "disagreements changed: update KNOWN_DISAGREEMENTS and say why"
    );
    // Since v3 every view binding is the one the contract computes.
    assert!(known.is_empty(), "v3 has no known disagreement");
    assert_eq!(total, 592, "every pflow/* vector is planned");
    assert_eq!(inapplicable, 32);
}

#[test]
fn every_divergence_is_described() {
    for name in differential::covered() {
        for d in differential::divergences_of(name)
            .iter()
            .chain(differential::pinned_of(name))
        {
            assert!(differential::DIVERGENCES.iter().any(|x| x.id == *d), "{d}");
        }
    }
}

fn forge() -> Option<PathBuf> {
    let required = std::env::var_os("PFLOW_SOLIDITY_REQUIRE_FORGE").is_some();
    let found = std::env::var_os("PATH").and_then(|p| {
        std::env::split_paths(&p)
            .map(|d| d.join("forge"))
            .find(|f| f.is_file())
    });
    match (&found, required) {
        (None, true) => panic!("PFLOW_SOLIDITY_REQUIRE_FORGE is set but forge is not on PATH"),
        (None, false) => eprintln!("forge not on PATH: skipping (make verify-solidity runs it)"),
        _ => {}
    }
    found
}

#[test]
fn foundry_project_passes() {
    let Some(forge) = forge() else { return };
    // cargo sets CARGO_TARGET_TMPDIR for integration tests; Bazel does not
    // (there, //backends/solidity runs these forge tests per standard).
    let dir = option_env!("CARGO_TARGET_TMPDIR")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("solidity-standards");
    let _ = std::fs::remove_dir_all(&dir);
    standard::write_project(&dir).unwrap();
    let out = Command::new(&forge)
        .args(["test", "--root"])
        .arg(&dir)
        .output()
        .expect("run forge");
    let text =
        String::from_utf8_lossy(&out.stdout).to_string() + &String::from_utf8_lossy(&out.stderr);
    let _ = std::fs::remove_dir_all(dir.join("out"));
    let _ = std::fs::remove_dir_all(dir.join("cache"));
    assert!(out.status.success(), "forge test failed:\n{text}");
    assert!(text.contains(" 0 failed"), "{text}");
}

/// N7: the pflow-kind errors are the spelling every backend converged on,
/// declared in every contract and listed in its manifest.
#[test]
fn pflow_kind_errors_are_the_converged_spelling() {
    const ERRORS: &[&str] = &[
        "error PflowGuardFalse(uint256 clause);",
        "error PflowInsufficientTokens();",
        "error PflowUnderflow();",
        "error PflowOverflow();",
        "error PflowGuardError();",
        "error PflowCapacityExceeded();",
        "error PflowInhibited();",
    ];
    let m = pflow_solidity::standard::manifest::realizations("", "test");
    for (s, c) in standard::emit_all() {
        let c = c.unwrap();
        let net = m["nets"]
            .as_array()
            .unwrap()
            .iter()
            .find(|n| n["net"] == s.id.as_str())
            .unwrap();
        for e in ERRORS {
            assert!(c.source.contains(e), "{}: {e}", s.id);
            assert!(
                net["extras"].as_array().unwrap().iter().any(|x| x["text"] == *e),
                "{}: manifest lacks {e}",
                s.id
            );
        }
    }
}
