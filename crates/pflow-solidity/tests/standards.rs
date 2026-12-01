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
fn the_vectors_are_conformance_v6() {
    let got = hex::encode(Sha256::digest(vectors::CONFORMANCE_JSON.as_bytes()));
    assert_eq!(got, vectors::CONFORMANCE_SHA256);
    let doc: serde_json::Value = serde_json::from_str(vectors::CONFORMANCE_JSON).unwrap();
    assert_eq!(doc["version"], 6);
    assert_eq!(doc["firings"].as_array().unwrap().len(), 666);
}

/// Every trace of a `pflow/*` net is planned for its contract: each valid
/// step is a contract call whose outcome the net and the contract agree on
/// (`traces::emit` stops otherwise), and the plans cover the file's steps.
#[test]
fn every_trace_step_is_planned() {
    let doc: serde_json::Value = serde_json::from_str(vectors::CONFORMANCE_JSON).unwrap();
    let (mut steps, mut valid, mut skipped) = (0, 0, 0);
    for (s, c) in standard::emit_all() {
        let c = c.unwrap();
        let t = standard::traces::tally(&c, &doc);
        assert!(t.traces > 0, "{}: no traces", s.id);
        steps += t.steps;
        valid += t.valid;
        skipped += t.skipped;
    }
    let in_file: usize = doc["traces"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|t| t["net"].as_str().unwrap().starts_with("pflow/"))
        .map(|t| t["steps"].as_array().unwrap().len())
        .sum();
    assert_eq!(steps, in_file);
    assert!(valid > 300, "{valid} valid steps");
    // A refused step a contract cannot be sent (the zero address as caller).
    assert!(skipped < steps / 5, "{skipped} of {steps} steps skipped");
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
                net["extras"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|x| x["text"] == *e),
                "{}: manifest lacks {e}",
                s.id
            );
        }
    }
}

/// The body of `function <head>` in an emitted contract.
fn body<'a>(src: &'a str, head: &str) -> Option<&'a str> {
    let f = src.split(&format!("    function {head}")).nth(1)?;
    f.split("\n    }\n").next()
}

/// A view's zero-address rule follows the part that owns its place, not the
/// net's declared errors: Combined declares ERC721InvalidOwner (its `vest*`
/// ERC-721) but its `balanceOf(address)` is the ERC-20's, which OZ answers
/// with 0 (found by pflow-cosmwasm's OZ-query oracle).
#[test]
fn balance_of_zero_follows_the_part() {
    for (s, c) in standard::emit_all() {
        let c = c.unwrap();
        let Some(b) = body(&c.source, "balanceOf(address account) public view") else {
            continue;
        };
        let erc721 = s
            .schema
            .state_by_id("owners")
            .is_some_and(|st| st.typ == "map[uint256]address");
        assert_eq!(
            b.contains("revert ERC721InvalidOwner(address(0))"),
            erc721,
            "{}: balanceOf(address(0)) {}",
            s.id,
            if erc721 {
                "must revert, as OZ's ERC721"
            } else {
                "is 0, as OZ's ERC20"
            }
        );
    }
    let combined = standard::emit_all()
        .into_iter()
        .find(|(s, _)| s.id == "pflow/Combined")
        .unwrap()
        .1
        .unwrap();
    assert!(combined
        .source
        .contains("error ERC721InvalidOwner(address owner);"));
    let b = body(&combined.source, "balanceOf(address account) public view").unwrap();
    assert!(
        !b.contains("ERC721InvalidOwner"),
        "Combined's ERC-20 balanceOf"
    );
}

/// OZ's AccessControlEnumerable.getRoleMember is EnumerableSet.at:
/// `_values[index]`, so an index at or past the count is Panic(0x32).
#[test]
fn get_role_member_past_the_count_panics() {
    let mut seen = 0;
    for (s, c) in standard::emit_all() {
        let c = c.unwrap();
        let Some(b) = body(&c.source, "getRoleMember(bytes32 role, uint256 index)") else {
            continue;
        };
        seen += 1;
        let check = b
            .find("if (index >= roleMemberCount[role])")
            .unwrap_or_else(|| panic!("{}", s.id));
        let read = b.find("return roleMembers[role][index + 1];").unwrap();
        assert!(
            check < read,
            "{}: the bound before the read (and before index + 1)",
            s.id
        );
        assert!(
            b.contains("mstore(0x00, 0x4e487b71)")
                && b.contains("mstore(0x20, 0x32)")
                && b.contains("revert(0x1c, 0x24)"),
            "{}",
            s.id
        );
    }
    assert!(seen >= 1, "AccessControlEnumerable emits getRoleMember");
}
