//! libpetri's verifier as an extra witness on a pflow net.
//!
//! The question libpetri answers is about the libpetri net the bridge built;
//! for a net the bridge accepted strictly, that net has the pflow net's
//! behaviour (see docs/PFLOW.md for the two places it does not: deadlock
//! wording and time). The verifier shells out to the `z3` executable
//! (`LIBPETRI_Z3` or `PATH`), so it is native-only.

use std::collections::BTreeMap;

use libpetri_verification::marking_state::MarkingState;
use libpetri_verification::property::SmtProperty;
use libpetri_verification::result::Verdict;
use libpetri_verification::smt_verifier::{z3_available, SmtVerifier};
use serde_json::{json, Value};

use crate::bridge::Bridged;

#[derive(Debug, Clone, Default)]
pub struct WitnessSpec {
    /// No reachable quiescent marking holds a token (libpetri `DeadlockFree`
    /// with no declared sinks).
    pub deadlock_free: bool,
    /// `place -> bound`: at most `bound` tokens in any reachable marking.
    pub bounds: BTreeMap<String, usize>,
    /// Groups of places of which no two are marked at once.
    pub mutex: Vec<Vec<String>>,
    pub timeout_ms: Option<u64>,
}

pub fn available() -> bool {
    z3_available()
}

fn verdict_json(v: &Verdict) -> Value {
    match v {
        Verdict::Proven { method, .. } => json!({"verdict": "proven", "method": method}),
        Verdict::Violated => json!({"verdict": "violated"}),
        Verdict::Unknown { reason } => json!({"verdict": "unknown", "reason": reason}),
    }
}

/// Runs the requested properties on the libpetri net, one verifier run each.
pub fn run(b: &Bridged, spec: &WitnessSpec) -> Value {
    if !z3_available() {
        return json!({"engine": "libpetri", "available": false, "reason": "the z3 executable was not found (LIBPETRI_Z3 or PATH)"});
    }
    let init = MarkingState::from_map(b.marking.iter().map(|(k, v)| (k.clone(), *v)).collect());
    let mut props: Vec<(String, SmtProperty)> = vec![];
    if spec.deadlock_free {
        props.push(("deadlock_free".into(), SmtProperty::DeadlockFree));
    }
    for (p, n) in &spec.bounds {
        props.push((
            format!("bound {p} <= {n}"),
            SmtProperty::PlaceBound {
                place: p.clone(),
                bound: *n,
            },
        ));
    }
    for g in &spec.mutex {
        props.push((
            format!("mutex {}", g.join(",")),
            SmtProperty::MutualExclusion { places: g.clone() },
        ));
    }
    let mut out = vec![];
    for (name, prop) in props {
        let mut v = SmtVerifier::for_net(&b.net)
            .initial_marking(init.clone())
            .property(prop);
        if let Some(ms) = spec.timeout_ms {
            v = v.timeout(ms);
        }
        let r = v.verify();
        let mut j = verdict_json(&r.verdict);
        j["property"] = json!(name);
        j["route"] = json!(format!("{:?}", r.route));
        if r.verdict.is_violated() {
            j["counterexample"] = json!(r.counterexample_transitions);
        }
        out.push(j);
    }
    json!({
        "engine": "libpetri",
        "available": true,
        "timed": !b.residue.timing.is_empty(),
        "results": out,
    })
}
