//! Mutants of the CEL validator: for every clause (top-level `&&`
//! conjunct, as written) of every `pflow/*` guard, the guard with that
//! clause dropped (replaced by `true`, so the other clauses keep their
//! numbers and errors) and, for a comparison, with the wrong comparison
//! (`>=` and `>`, `<=` and `<` swapped, `==` and `!=` swapped). pflow-cel
//! evaluates exactly the CEL it is handed, so a translator that dropped or
//! flipped a clause would be these nets. Each mutant must be killed:
//!
//! 1. by the conformance vectors: some vector of its net gets a different
//!    verdict (validity, violation, place or error); else
//! 2. by the seeded walks: some transaction a walk sends
//!    (`standards::walk`, seeds 1..=40) gets a different verdict from
//!    pflow-cel with the mutant than without. The walks pin a guard-pinned
//!    binding only half the time, which the vectors, built from firings and
//!    one refusal per clause with an error, do not exercise; else
//! 3. by a walk's transaction with one binding changed (a number by one or
//!    to zero, an address to another account, a bool flipped, a struct
//!    field by one or flipped), with or without the bindings the guard pins
//!    by equality (`x == e`, `x.f == e`) pinned again from it: what a
//!    client that miscomputes a guard-pinned binding (`current`, `shares`,
//!    `index`) sends, or one that computes the rest consistently from a
//!    changed input (`now = 0`);
//!
//! else it is listed in [`EQUIVALENT`] with why no transaction tells it
//! apart. The test fails on a survivor and on a listed mutant some
//! transaction kills.

use std::collections::BTreeMap;

use pflow_cel::{propose_firing, validate_firing, Bindings, Marking, Net};
use pflow_tokenmodel::standards::{self, walk};
use pflow_tokenmodel::firing::eval;
use pflow_tokenmodel::guard::{self, Node};
use pflow_tokenmodel::{acl, Schema};
use serde_json::Value;

fn doc() -> Value {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/testdata/conformance.json");
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

fn obj(v: &Value) -> Marking {
    serde_json::from_value(v.clone()).unwrap_or_default()
}

/// The verdict `net` gives a vector: `valid`, or `kind@at:error`.
fn verdict(net: &Net, x: &Value) -> String {
    match validate_firing(
        net,
        &obj(&x["marking_in"]),
        x["transition"].as_str().unwrap(),
        &obj(&x["bindings"]),
        &obj(&x["marking_out"]),
    ) {
        Ok(()) => "valid".into(),
        Err(v) => format!("{}@{}:{}", v.kind.as_str(), v.at, v.error),
    }
}

fn flip(op: &str) -> Option<&'static str> {
    Some(match op {
        ">=" => ">",
        ">" => ">=",
        "<=" => "<",
        "<" => "<=",
        "==" => "!=",
        "!=" => "==",
        _ => return None,
    })
}

/// `(id, category, mutated guard)` for every clause of `g`.
fn mutants(t: &str, g: &str) -> Vec<(String, &'static str, String)> {
    let Ok(Some(n)) = guard::compile(g) else { return Vec::new() };
    let cs: Vec<String> = n.conjuncts().iter().map(|c| format!("({c})")).collect();
    let mut out = Vec::new();
    for (i, c) in n.conjuncts().iter().enumerate() {
        let with = |x: String| {
            let mut v = cs.clone();
            v[i] = x;
            v.join(" && ")
        };
        out.push((format!("{t}/{}/dropped", i + 1), "dropped-clause", with("(true)".into())));
        if let Node::Binary { op, left, right } = c {
            if let Some(f) = flip(op) {
                let m = Node::Binary { op: f.into(), left: left.clone(), right: right.clone() };
                out.push((format!("{t}/{}/{op}->{f}", i + 1), "wrong-comparison", with(format!("({m})"))));
            }
        }
    }
    out
}

/// Mutants no transaction tells apart from the guard, with why.
const EQUIVALENT: &[(&str, &str)] = &[
    ("pflow/ERC5725 revoke/3/dropped", REVOKED_NOT_REVOCABLE),
    ("pflow/Combined vestRevoke/3/dropped", REVOKED_NOT_REVOCABLE),
];

/// Why ERC-5725's `schedules[tokenId].revokedAt == 0` is redundant over
/// every reachable marking: `create` writes a schedule with `revokedAt` 0,
/// and `revoke`, the only transition that sets `revokedAt`, sets
/// `revocable` false in the same write, so clause 2 (`revocable`) already
/// refuses every schedule clause 3 would. Only a marking no firing reaches
/// tells them apart, and the mutant set changes transactions, not
/// markings.
const REVOKED_NOT_REVOCABLE: &str = "revoke sets revokedAt and clears revocable in one write, so clause 2 refuses every reachable schedule clause 3 would";

/// The CEL verdict of proposing a transaction: the output, or the violation.
fn proposed(net: &Net, m: &Marking, t: &str, b: &Bindings) -> String {
    match propose_firing(net, m, t, b) {
        Ok(out) => serde_json::to_string(&out).unwrap(),
        Err(v) => format!("{}@{}:{}", v.kind.as_str(), v.at, v.error),
    }
}

/// The values one changed binding tries in place of `v`.
fn nudges(v: &Value) -> Vec<Value> {
    use serde_json::json;
    match v {
        Value::Bool(b) => vec![json!(!b)],
        Value::Number(n) => {
            let n = n.as_i64().unwrap_or(0);
            let mut out = vec![json!(n + 1), json!(0)];
            if n > 0 {
                out.push(json!(n - 1));
            }
            out.retain(|x| x != v);
            out
        }
        Value::String(x) if x.len() == 42 => [walk::ADMIN, walk::MINTER, walk::B, walk::C, walk::ZERO]
            .iter()
            .filter(|a| *a != x)
            .map(|a| json!(a))
            .collect(),
        Value::Object(o) => o
            .iter()
            .filter_map(|(k, f)| {
                let x = match f {
                    Value::Bool(b) => json!(!b),
                    _ => json!(f.as_i64()? + 1),
                };
                let mut o2 = o.clone();
                o2.insert(k.clone(), x);
                Some(Value::Object(o2))
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// `b` with the bindings `g` pins by equality (`x == e`, `e == x`,
/// `x.f == e`), other than `keep`, set to what `e` evaluates to; twice, so
/// a pin that reads another is settled.
fn repin(s: &Schema, g: &Node, m: &Marking, b: &Bindings, keep: &str) -> Bindings {
    let mut b = b.clone();
    for _ in 0..2 {
        for c in g.conjuncts() {
            let Node::Binary { op, left, right } = c else { continue };
            if op != "==" {
                continue;
            }
            for (l, r) in [(left, right), (right, left)] {
                let (x, field) = match l.as_ref() {
                    Node::Identifier(x) => (x, None),
                    Node::Field { object, field } => match object.as_ref() {
                        Node::Identifier(x) => (x, Some(field)),
                        _ => continue,
                    },
                    _ => continue,
                };
                if x == keep || x == "caller" || !b.contains_key(x) || s.state_by_id(x).is_some() {
                    continue;
                }
                let Ok(v) = eval::eval_value(r, s, m, &b) else { continue };
                match field {
                    None => {
                        b.insert(x.clone(), v);
                    }
                    Some(f) => {
                        if let Some(Value::Object(o)) = b.get_mut(x) {
                            o.insert(f.clone(), v);
                        }
                    }
                }
                break;
            }
        }
    }
    b
}

/// 400 transactions per transition the seeded walks sent, spread over them.
fn walk_steps(net_id: &str) -> BTreeMap<String, Vec<(Marking, Bindings)>> {
    let mut out: BTreeMap<String, Vec<(Marking, Bindings)>> = BTreeMap::new();
    let Some(s) = standards::all().into_iter().find(|s| s.id == net_id) else { return out };
    for seed in 1..=40u64 {
        walk::walk(&s, seed, walk::steps_for(&s), &mut |_, st| {
            out.entry(st.action.to_string())
                .or_default()
                .push((st.before.clone(), st.bindings.clone()));
        });
    }
    // 400 spread evenly over all of them: late steps reach markings early
    // ones do not (a revoke after a claim).
    for v in out.values_mut() {
        if v.len() > 400 {
            let n = v.len();
            *v = (0..400).map(|i| v[i * n / 400].clone()).collect();
        }
    }
    out
}

/// Slow in a debug build (minutes): CI runs it in release,
/// `make mutants-cel`.
#[test]
#[ignore = "release build: make mutants-cel"]
fn every_clause_mutant_is_killed() {
    let d = doc();
    let firings = d["firings"].as_array().unwrap();
    let mut killed: BTreeMap<String, usize> = BTreeMap::new();
    let mut survivors = Vec::new();
    let mut equivalent_killed = Vec::new();
    for (name, n) in d["nets"].as_object().unwrap() {
        if !name.starts_with("pflow/") {
            continue;
        }
        let net: Net = serde_json::from_value(n.clone()).unwrap();
        let xs: Vec<&Value> = firings.iter().filter(|x| x["net"] == name.as_str()).collect();
        let want: Vec<String> = xs.iter().map(|x| verdict(&net, x)).collect();
        let steps = walk_steps(name);
        for (ai, a) in net.schema.actions.iter().enumerate() {
            for (id, cat, g) in mutants(&a.id, &a.guard) {
                let mut m = net.clone();
                m.schema.actions[ai].guard = g;
                let m = Net::new(m.schema);
                let dead = xs
                    .iter()
                    .zip(&want)
                    .any(|(x, w)| x["transition"] == a.id.as_str() && &verdict(&m, x) != w);
                let full = format!("{name} {id}");
                let listed = EQUIVALENT.iter().any(|(e, _)| *e == full);
                let t = a.id.as_str();
                let sent = steps.get(t).map(Vec::as_slice).unwrap_or(&[]);
                let differs = |mk: &Marking, b: &Bindings| proposed(&net, mk, t, b) != proposed(&m, mk, t, b);
                let tier = if dead {
                    Some("vectors")
                } else if sent.iter().any(|(mk, b)| differs(mk, b)) {
                    Some("walks")
                } else {
                    let g = acl::action_guard(&net.schema, a).ok().flatten();
                    sent.iter()
                        .any(|(mk, b)| {
                            b.iter().any(|(k, v)| {
                                nudges(v).into_iter().any(|x| {
                                    let mut b2 = b.clone();
                                    b2.insert(k.clone(), x);
                                    differs(mk, &b2)
                                        || g.as_ref().is_some_and(|g| {
                                            differs(mk, &repin(&net.schema, g, mk, &b2, k))
                                        })
                                })
                            })
                        })
                        .then_some("nudged walks")
                };
                match (tier, listed) {
                    (Some(tier), false) => *killed.entry(format!("{cat} by {tier}")).or_default() += 1,
                    (Some(_), true) => equivalent_killed.push(full),
                    (None, true) => *killed.entry(format!("{cat} equivalent")).or_default() += 1,
                    (None, false) => survivors.push(full),
                }
            }
        }
    }
    println!("killed: {killed:?}, survivors: {}", survivors.len());
    for s in &survivors {
        println!("SURVIVOR {s}");
    }
    assert!(survivors.is_empty(), "{} mutants survive: {survivors:#?}", survivors.len());
    assert!(equivalent_killed.is_empty(), "listed as equivalent, yet killed: {equivalent_killed:#?}");
}
