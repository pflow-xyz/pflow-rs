//! Conformance v6 traces as Foundry tests of the generated contracts.
//!
//! A trace is a path through the net's bounded reachability graph, from
//! genesis (`pflow-cel`'s `conformance.json`, `traces`). One test replays one
//! trace on one deployed harness, carrying the contract's storage from step
//! to step, which a v5 vector (load a marking, fire once) cannot do:
//!
//! - after deploy, storage holds the net's genesis marking;
//! - a valid step is fired with the step's bindings and must emit its event;
//!   afterwards storage holds the step's marking, every key the trace ever
//!   mentions (a key the marking omits must read zero);
//! - a refused step must revert with exactly the revert data the violation
//!   maps to ([`vectors`]'s mapping, the same one the v5 vectors use) and
//!   leave storage as it was: the same full check follows it;
//! - after every step each P-invariant of the net (`invariants` in the
//!   file) is summed over the storage keys of the trace and compared with
//!   its genesis value. The sum reads the contract's own getters, not the
//!   expected marking, so it holds a backend to the invariant even where
//!   the marking the step expects were wrong.
//!
//! A refused step a backend cannot send (`not_a_call` classes in
//! [`vectors::NOT_A_CALL`]) is skipped: it changes nothing. A valid step
//! must be a call: the generator leaves out those that are not.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use pflow_tokenmodel::firing::{self, Marking, Net};
use pflow_tokenmodel::firing::value::state_type;
use pflow_tokenmodel::guard;
use serde_json::{json, Value};

use super::plan::keys_and_leaf;
use super::vectors::{self, expected_revert, ident, key_lit, lit, plan_one, slots, Arr, Class, Outcome};
use super::Contract;

/// What the traces of one contract came to, for reports.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Tally {
    pub traces: usize,
    pub steps: usize,
    pub valid: usize,
    pub refused: usize,
    /// Refused steps skipped as not a contract call.
    pub skipped: usize,
}

type Key = (String, Vec<String>);

/// The storage keys of one trace: every key a marking holds, and for a
/// place keyed by addresses, every address the trace mentions at that key
/// position (so a write to the wrong account is read back).
fn universe(s: &pflow_tokenmodel::Schema, markings: &[Marking], addresses: &BTreeSet<String>) -> BTreeSet<Key> {
    let mut seen: BTreeMap<(String, usize), BTreeSet<String>> = BTreeMap::new();
    let mut out: BTreeSet<Key> = BTreeSet::new();
    for m in markings {
        for (k, _) in slots(s, m) {
            for (i, x) in k.1.iter().enumerate() {
                seen.entry((k.0.clone(), i)).or_default().insert(x.clone());
            }
            out.insert(k);
        }
    }
    for st in &s.states {
        let (kt, _) = keys_and_leaf(&state_type(st));
        if kt.is_empty() || kt.len() > 2 {
            continue;
        }
        let mut axes: Vec<Vec<String>> = Vec::new();
        for (i, ty) in kt.iter().enumerate() {
            let mut a: BTreeSet<String> = seen.get(&(st.id.clone(), i)).cloned().unwrap_or_default();
            if ty == "address" {
                a.extend(addresses.iter().cloned());
            }
            axes.push(a.into_iter().collect());
        }
        let size: usize = axes.iter().map(Vec::len).product();
        if size == 0 || size > 80 {
            continue;
        }
        let mut all: Vec<Vec<String>> = vec![Vec::new()];
        for axis in &axes {
            all = all
                .into_iter()
                .flat_map(|p| {
                    axis.iter().map(move |x| {
                        let mut q = p.clone();
                        q.push(x.clone());
                        q
                    })
                })
                .collect();
        }
        out.extend(all.into_iter().map(|k| (st.id.clone(), k)));
    }
    out
}

fn addresses_in(v: &Value, out: &mut BTreeSet<String>) {
    match v {
        Value::String(s) if s.len() == 42 && s.starts_with("0x") => {
            out.insert(s.clone());
        }
        Value::Array(xs) => xs.iter().for_each(|x| addresses_in(x, out)),
        Value::Object(m) => {
            for (k, x) in m {
                if k.len() == 42 && k.starts_with("0x") {
                    out.insert(k.clone());
                }
                addresses_in(x, out);
            }
        }
        _ => {}
    }
}

/// `require` lines: storage at each key of `keys` holds what `want` says
/// (zero where it omits the key).
fn checks(f: &mut String, s: &pflow_tokenmodel::Schema, n: &str, keys: &BTreeSet<Key>, want: &Marking) {
    let wanted = slots(s, want);
    for k in keys {
        let st = s.state_by_id(&k.0).unwrap();
        let (kt, leaf) = keys_and_leaf(&state_type(st));
        let w = wanted.get(k).cloned().unwrap_or(Value::Null);
        let kargs: Vec<String> = k.1.iter().zip(&kt).map(|(key, ty)| key_lit(key, ty)).collect();
        let label = format!("{}{}", k.0, k.1.iter().map(|x| format!("[{}]", &x[x.len().saturating_sub(4)..])).collect::<String>());
        if let Some(sty) = s.struct_type(&leaf) {
            let names: Vec<String> =
                sty.fields.iter().map(|fl| format!("{} {}", super::plan::sol_scalar(&fl.typ), fl.name)).collect();
            let _ = writeln!(f, "        {{\n            ({}) = h.{}({});", names.join(", "), k.0, kargs.join(", "));
            for fl in &sty.fields {
                let fv = w.get(&fl.name).cloned().unwrap_or(Value::Null);
                let _ = writeln!(
                    f,
                    "            require({} == {}, \"{label}.{}\");",
                    fl.name,
                    lit(&fv, &super::plan::sol_scalar(&fl.typ), n, s),
                    fl.name
                );
            }
            f.push_str("        }\n");
        } else {
            let _ = writeln!(f, "        require(h.{}({}) == {}, \"{label}\");", k.0, kargs.join(", "), lit(&w, &leaf, n, s));
        }
    }
}

/// Appends the trace tests of `contract` found in `doc` to `f`, the body of
/// its conformance test contract.
pub fn emit(f: &mut String, contract: &Contract, doc: &Value, net: &Net) -> Tally {
    let s = &net.schema;
    let n = &contract.name;
    let h = format!("{n}Harness");
    let mut tally = Tally::default();
    let invs: Vec<&Value> = doc["invariants"]
        .as_array()
        .map(|a| a.iter().filter(|i| i["net"].as_str() == Some(contract.net.as_str())).collect())
        .unwrap_or_default();
    let traces: Vec<&Value> = doc["traces"]
        .as_array()
        .map(|a| a.iter().filter(|t| t["net"].as_str() == Some(contract.net.as_str())).collect())
        .unwrap_or_default();
    for (ti, t) in traces.iter().enumerate() {
        let name = t["name"].as_str().unwrap();
        let initial = firing::canonical(s, &serde_json::from_value::<Marking>(t["initial"].clone()).unwrap());
        // Pass 1: the markings, and a plan per step.
        let mut markings = vec![initial.clone()];
        let mut plans = Vec::new();
        let mut addresses = BTreeSet::new();
        let mut m = initial.clone();
        for (i, st) in t["steps"].as_array().unwrap().iter().enumerate() {
            addresses_in(&st["bindings"], &mut addresses);
            let valid = st["expect"]["valid"].as_bool() == Some(true);
            let after = if valid {
                firing::canonical(s, &serde_json::from_value::<Marking>(st["marking"].clone()).unwrap())
            } else {
                m.clone()
            };
            let mut x = json!({
                "name": format!("{name}/{i}"), "net": contract.net, "transition": st["transition"],
                "bindings": st["bindings"], "marking_in": m, "marking_out": after, "expect": st["expect"],
            });
            if let Some(c) = st.get("not_a_call") {
                x["not_a_call"] = c.clone();
            }
            let plan = plan_one(contract, net, &x);
            if valid {
                assert!(
                    matches!(plan.class, Class::Agree),
                    "{name} step {i}: a valid step must be a contract call that agrees: {:?}",
                    plan.class
                );
                m = after.clone();
                markings.push(after);
            }
            plans.push((plan, valid, m.clone()));
        }
        for mk in &markings {
            addresses_in(&serde_json::to_value(mk).unwrap(), &mut addresses);
        }
        let keys = universe(s, &markings, &addresses);

        // The state checks, one per distinct marking; the invariant sums.
        let fname = format!("t{ti:02}");
        for (k, mk) in markings.iter().enumerate() {
            let _ = writeln!(f, "\n    function _{fname}_at{k}({h} h) internal view {{");
            checks(f, s, n, &keys, mk);
            f.push_str("    }\n");
        }
        let _ = writeln!(f, "\n    function _{fname}_inv({h} h) internal view {{");
        for (ii, inv) in invs.iter().enumerate() {
            let _ = writeln!(f, "        {{\n            int256 sum{ii} = 0;");
            for term in inv["terms"].as_array().unwrap() {
                let place = term["place"].as_str().unwrap();
                let w = term["weight"].as_i64().unwrap();
                let st = s.state_by_id(place).unwrap();
                let (kt, _) = keys_and_leaf(&state_type(st));
                for k in keys.iter().filter(|k| k.0 == place) {
                    let kargs: Vec<String> = k.1.iter().zip(&kt).map(|(key, ty)| key_lit(key, ty)).collect();
                    let read = format!("h.{place}({})", kargs.join(", "));
                    if term["agg"] == "count" {
                        let _ = writeln!(f, "            if ({read} != address(0)) sum{ii} += {w};");
                    } else {
                        let _ = writeln!(f, "            sum{ii} += int256({w}) * int256({read});");
                    }
                }
            }
            let _ = writeln!(
                f,
                "            require(sum{ii} == int256({}), \"invariant {}\");\n        }}",
                inv["total"].as_i64().unwrap(),
                inv["id"].as_str().unwrap()
            );
        }
        f.push_str("    }\n");

        // The test.
        let _ = writeln!(
            f,
            "\n    // trace {name} ({} steps): the net's bounded reachability graph, replayed on one deployment",
            t["steps"].as_array().unwrap().len()
        );
        let _ = writeln!(f, "    function test_trace_{ti:02}_{}() public {{", ident(name));
        let _ = writeln!(f, "        {h} h = deploy();\n        _{fname}_at0(h);\n        _{fname}_inv(h);");
        let mut at = 0usize;
        tally.traces += 1;
        for (i, (plan, valid, m_after)) in plans.iter().enumerate() {
            tally.steps += 1;
            let st = &t["steps"][i];
            if let Class::Inapplicable(c) = &plan.class {
                tally.skipped += 1;
                let _ = writeln!(f, "        // step {i} {}: not a contract call ({c}); it changes nothing", plan.transition);
                continue;
            }
            let p = contract.plan(&plan.transition).unwrap();
            let _ = writeln!(f, "        // step {i}: {} expects {}", plan.transition, plan.expect);
            f.push_str("        {\n");
            let mut arr = Arr { pre: String::new(), n: 0 };
            if let Some(w) = plan.warp {
                let _ = writeln!(f, "        vm.warp({w});");
            }
            let caller = plan.bindings.get("caller").cloned().unwrap_or(Value::Null);
            let mut args = vec![lit(&caller, "address", n, s)];
            for pv in p.net_params.iter().chain(p.callbacks.iter().map(|c| &c.var)) {
                let val = plan.bindings.get(&pv.net).cloned().unwrap_or(Value::Null);
                args.push(arr.arg(&val, &pv.ty, n, s));
            }
            f.push_str(&arr.pre);
            let call = format!("        h.pflowFire_{}({});\n", plan.transition, args.join(", "));
            match &plan.contract {
                Outcome::Invalid { .. } => {
                    assert!(!valid, "{name} step {i}: the contract refuses a valid step");
                    let _ = writeln!(f, "        vm.expectRevert({});", expected_revert(contract, p, plan, s));
                    f.push_str(&call);
                    tally.refused += 1;
                }
                Outcome::Valid(_) => {
                    assert!(*valid, "{name} step {i}: the contract accepts a refused step");
                    let action = s.action_by_id(&plan.transition).unwrap();
                    if let Some(ev) = s.event_by_id(&action.event_id) {
                        let eb = action.event_bindings.clone().unwrap_or_default();
                        let mut bb = plan.bindings.clone();
                        bb.entry("caller".into()).or_insert(caller.clone());
                        let mut earr = Arr { pre: String::new(), n: 100 };
                        let mut eargs = Vec::new();
                        for prm in &ev.parameters {
                            let node = guard::parse(&eb[&prm.name]).unwrap();
                            let val = vectors::eval_expr(&node, s, &plan.marking_in, &bb);
                            eargs.push(earr.arg(&val, &prm.typ, n, s));
                        }
                        f.push_str(&earr.pre);
                        f.push_str("        vm.expectEmit(true, true, true, true, address(h));\n");
                        let _ = writeln!(f, "        emit {}({});", ev.id, eargs.join(", "));
                    }
                    f.push_str(&call);
                    at += 1;
                    tally.valid += 1;
                }
            }
            f.push_str("        }\n");
            let _ = m_after;
            let _ = st;
            let _ = writeln!(f, "        _{fname}_at{at}(h);\n        _{fname}_inv(h);");
        }
        f.push_str("    }\n");
    }
    tally
}

/// What [`emit`] writes, without the text.
pub fn tally(contract: &Contract, doc: &Value) -> Tally {
    let Some(net) = vectors::net_of(doc, &contract.net) else { return Tally::default() };
    emit(&mut String::new(), contract, doc, &net)
}
