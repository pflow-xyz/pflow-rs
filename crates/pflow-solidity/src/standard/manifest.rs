//! pflow-solidity's realization manifest for the canonical standards, in
//! the ontology's `pflow-contract-manifest` format, version 1.2
//! (stackdump/ontology-pflow-xyz `docs/contract-manifest.md`): for every
//! net element (`<net-id>#<kind>:<local>`, `standards::element_ids`) what
//! the generated source realizes it with, read off the emitter as it emits
//! (nothing is matched against the text afterwards); what the contract has
//! that the net does not (extras); the elements it does not realize (gaps);
//! and each conformance vector's standing against the contract, per
//! transition.

use std::collections::BTreeSet;

use pflow_tokenmodel::standards;
use serde_json::{json, Value};

use super::vectors::{self, Class};
use super::Contract;

/// The manifest format (ontology-pflow-xyz `docs/contract-manifest.md`).
pub const FORMAT: &str = "pflow-contract-manifest";

/// The format version the realization manifests are written in: 1.2, a
/// JSON number, as the format spells it (`"version": 1.2`). It carries the
/// 1.1 keys (`checked_by`, `contract`), the 1.1 artifact kinds and vector
/// results, and the 1.2 artifact kind `solidity.view` (a view function: a
/// declared view, or `supportsInterface` for an interface).
pub const VERSION: f64 = 1.2;

/// The format version of the standards dump: 1.1 (views, interfaces and
/// clause errors). Format 1.2 adds artifact kinds only, which a standards
/// dump has none of, so the dump stays 1.1 and its bytes (and the
/// `standards_sha256` every backend's manifest names) do not move.
pub const STANDARDS_VERSION: f64 = 1.1;

/// The suite label of the vectors: [`vectors::suite`], read off the pinned
/// conformance file (shared with the CEL manifest).
pub fn suite() -> &'static str {
    vectors::suite()
}

fn row_key(v: &Value, first: &str) -> (String, String, String) {
    let s = |k: &str| v[k].as_str().unwrap_or("").to_string();
    (s(first), s("artifact_kind"), s("symbol"))
}

/// One net's entry.
pub fn net_entry(s: &standards::Standard, c: &Contract) -> Value {
    let ids = standards::element_ids(&s.id, &s.schema);
    let mut rs: Vec<Value> = c
        .realizations
        .iter()
        .map(|r| json!({"element": r.element, "artifact_kind": r.artifact_kind, "symbol": r.symbol, "text": r.text}))
        .collect();
    rs.sort_by_key(|a| row_key(a, "element"));
    rs.dedup();
    let realized: BTreeSet<&str> = c.realizations.iter().map(|r| r.element.as_str()).collect();
    let mut gaps = Vec::new();
    for id in &ids {
        if realized.contains(id.as_str()) {
            continue;
        }
        let reason = if id.contains("#constraint:") {
            "an invariant over every key of a place: not checked on chain; the conformance vectors check it firing by firing"
        } else {
            "the generated source has nothing for it"
        };
        gaps.push(json!({"element": id, "reason": reason}));
    }
    let n = &c.name;
    let mut extras = vec![
        json!({"attached_to": s.id, "artifact_kind": "solidity.error", "symbol": format!("{n}.PflowGuardFalse"), "text": "error PflowGuardFalse(uint256 clause);",
               "note": "a guard clause (1-based, as written) is false; OZ's own error where OZ names one (OwnableInvalidOwner, AccessControlBadConfirmation)"}),
        json!({"attached_to": s.id, "artifact_kind": "solidity.error", "symbol": format!("{n}.PflowGuardError"), "text": "error PflowGuardError();",
               "note": "guard arithmetic left int64 or divided by zero (the firing rule's guard_error)"}),
        json!({"attached_to": s.id, "artifact_kind": "solidity.error", "symbol": format!("{n}.PflowUnderflow"), "text": "error PflowUnderflow();",
               "note": "the firing rule's underflow"}),
        json!({"attached_to": s.id, "artifact_kind": "solidity.error", "symbol": format!("{n}.PflowOverflow"), "text": "error PflowOverflow();",
               "note": "the firing rule's overflow: a place above int64"}),
        json!({"attached_to": s.id, "artifact_kind": "solidity.error", "symbol": format!("{n}.PflowInsufficientTokens"), "text": "error PflowInsufficientTokens();",
               "note": "the firing rule's insufficient_tokens: a token place lacks what an input or read arc takes"}),
        json!({"attached_to": s.id, "artifact_kind": "solidity.error", "symbol": format!("{n}.PflowInhibited"), "text": "error PflowInhibited();",
               "note": "the firing rule's inhibited: an inhibitor arc's place holds its weight"}),
        json!({"attached_to": s.id, "artifact_kind": "solidity.error", "symbol": format!("{n}.PflowCapacityExceeded"), "text": "error PflowCapacityExceeded();",
               "note": "the firing rule's capacity_exceeded: a token place above its capacity"}),
    ];
    for p in &c.plans {
        for (v, _) in &p.derived {
            extras.push(json!({"attached_to": format!("{}#transition:{}", s.id, p.action), "artifact_kind": "solidity.local",
                "symbol": format!("{n}.{}.{}", p.action, v.sol), "text": null,
                "note": "an argument the guard pins, derived from storage by the external function; the internal firing still checks the clause"}));
        }
    }
    for m in &c.inverse {
        extras.push(json!({"attached_to": format!("{}#place:{m}", s.id), "artifact_kind": "solidity.mapping",
            "symbol": format!("{n}._pflowPos_{m}"), "text": null,
            "note": "where each address sits in the place, kept with it, so the external function can derive the index the net pins"}));
    }
    extras.sort_by_key(|a| row_key(a, "attached_to"));
    let mut vs = Vec::new();
    for v in vectors::plan_all(c) {
        let result = match &v.class {
            Class::Agree => "agree",
            Class::KnownDisagreement(_) => "known_disagreement",
            Class::Inapplicable(_) => "not_a_contract_call",
        };
        let mut row = json!({
            "id": v.name, "suite": suite(),
            "transition": format!("{}#transition:{}", s.id, v.transition),
            "expect": v.expect,
            "contract": v.contract.label(),
            "result": result,
        });
        // The "not a call" class this backend skipped the vector for.
        if let Class::Inapplicable(class) = &v.class {
            row["not_a_call"] = json!(class);
        }
        vs.push(row);
    }
    vs.sort_by(|a, b| a["id"].as_str().cmp(&b["id"].as_str()));
    gaps.sort_by(|a, b| a["element"].as_str().cmp(&b["element"].as_str()));
    json!({
        "net": s.id, "status": "generated", "reason": null,
        "file": format!("target/solidity-standards/src/{n}.sol"),
        "realizations": rs, "extras": extras, "gaps": gaps, "vectors": vs,
    })
}

/// The realization manifest over `standards::all()`. `standards_sha256`
/// is the sha256 of the standards dump it refers to.
pub fn realizations(standards_sha256: &str, builder_version: &str) -> Value {
    let mut nets = Vec::new();
    for (s, c) in super::emit_all() {
        match c {
            Ok(c) => nets.push(net_entry(&s, &c)),
            Err(e) => nets.push(
                json!({"net": s.id, "status": "refused", "reason": e.to_string(),
                "file": null, "realizations": [], "extras": [], "gaps": [], "vectors": []}),
            ),
        }
    }
    nets.sort_by(|a, b| a["net"].as_str().cmp(&b["net"].as_str()));
    json!({
        "format": FORMAT,
        "version": VERSION,
        "kind": "realizations",
        "backend": "solidity",
        "provenance": {
            "builder": format!("pflow-solidity {builder_version}"),
            "build_target": "solidity",
            "source_repo": "pflow-xyz/pflow-rs",
            "source_path": "crates/pflow-solidity/src/standard",
            "checked_by": "make verify-solidity: forge test over every vector marked agree or known_disagreement, and the OpenZeppelin differential",
        },
        "standards_sha256": standards_sha256,
        "nets": nets,
    })
}
