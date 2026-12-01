//! Conformance vectors as Foundry tests.
//!
//! A vector (pflow-cel's `conformance.json`, or one a seeded walk of a
//! standard makes) says: from `marking_in`, firing `transition` with
//! `bindings` is valid and yields `marking_out`, or breaks a rule. For each
//! one this module writes a Foundry test that runs it against the
//! *generated contract*:
//!
//! 1. deploy a probe (the contract, inheriting, with its initial marking
//!    skipped) and write `marking_in` into storage;
//! 2. realize the bindings the contract computes itself: `now` is
//!    `vm.warp`; a callback's answer is the code at the receiver (`vm.etch`
//!    of an accepting or refusing receiver, or no code); a signature or a
//!    proof is forced through the probe's override of the binding hook;
//! 3. call the function as `caller` (`vm.prank`) with the vector's
//!    arguments, ABI-encoded;
//! 4. require the outcome the contract's specification gives: success and
//!    every touched storage cell equal to the expected marking, and the
//!    transition's event; or a revert with the error for that violation.
//!
//! A vector the contract cannot be put to is **not applicable**, with the
//! reason: a binding the ABI has no slot for (a missing parameter, a
//! negative `uint256`, an extra name), a value the contract computes from
//! state that the vector supplies differently (`current`, `maxWithdraw`),
//! a declared binding the vector leaves out (the chain always has a clock
//! and a callee). Each is listed, never counted as a pass.
//!
//! The expected outcome is computed from the contract's plan, not copied
//! from the vector, and then compared with the vector's expectation: when
//! the two differ the vector *fails* on this backend, and the disagreement
//! is listed.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use pflow_tokenmodel::firing::{
    self, canonical, eval,
    value::{class_of, state_type, LeafClass, ValueType},
    Bindings, Marking, Native, Net,
};
use pflow_tokenmodel::guard::Node;
use pflow_tokenmodel::schema::BindingSource;
use pflow_tokenmodel::{ArcType, Schema};
use serde_json::{json, Value};

use super::expr::{address_lit, bytes32_lit, is_address_text, is_bytes32_text, string_lit, Sol};
use super::plan::{How, Pin, Plan, View};
use super::Contract;

/// One conformance vector.
#[derive(Debug, Clone)]
pub struct Vector {
    pub suite: String,
    pub name: String,
    pub net: String,
    pub transition: String,
    pub bindings: Bindings,
    pub marking_in: Marking,
    pub marking_out: Marking,
    /// `None` for valid, else `(kind, at)`.
    pub expect: Option<(String, String)>,
}

impl Vector {
    pub fn expect_label(&self) -> String {
        match &self.expect {
            None => "valid".into(),
            Some((k, _)) => k.clone(),
        }
    }
}

/// Reads a pflow-cel conformance file: its nets and its firings.
pub fn load(doc: &Value, suite: &str) -> Result<(BTreeMap<String, Net>, Vec<Vector>), String> {
    let mut nets = BTreeMap::new();
    for (k, v) in doc["nets"].as_object().ok_or("no nets")? {
        let n: Net = serde_json::from_value(v.clone()).map_err(|e| format!("net {k}: {e}"))?;
        nets.insert(k.clone(), n);
    }
    let obj = |v: &Value| -> Marking { serde_json::from_value(v.clone()).unwrap_or_default() };
    let mut out = Vec::new();
    for x in doc["firings"].as_array().ok_or("no firings")? {
        let e = &x["expect"];
        out.push(Vector {
            suite: suite.to_string(),
            name: x["name"].as_str().unwrap_or("").to_string(),
            net: x["net"].as_str().unwrap_or("").to_string(),
            transition: x["transition"].as_str().unwrap_or("").to_string(),
            bindings: obj(&x["bindings"]),
            marking_in: obj(&x["marking_in"]),
            marking_out: obj(&x["marking_out"]),
            expect: if e["valid"].as_bool().unwrap_or(false) {
                None
            } else {
                Some((
                    e["violation"].as_str().unwrap_or("").to_string(),
                    e["at"].as_str().unwrap_or("").to_string(),
                ))
            },
        });
    }
    Ok((nets, out))
}

/// What the contract does with a call, by its own specification.
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    Fires(Marking),
    /// The violation kind (the vectors' name), where, and the exact revert
    /// data (a Solidity expression of type `bytes`) or, for an error with
    /// computed arguments, only its selector.
    Reverts {
        kind: String,
        at: String,
        data: RevertData,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub enum RevertData {
    /// `abi.encodeWithSelector(...)`, compared byte for byte.
    Exact(String),
    /// The error's selector (`C.Err.selector`), compared on the first four
    /// bytes.
    Selector(String),
    /// No data: a call to a function that does not exist.
    Empty,
}

/// A vector, as this backend runs it.
#[derive(Debug, Clone)]
pub struct Case {
    pub vector: Vector,
    /// The test function's body, or why the vector does not apply.
    pub test: Result<Test, String>,
}

#[derive(Debug, Clone)]
pub struct Test {
    pub fn_name: String,
    pub body: String,
    pub outcome: Outcome,
    /// The contract's outcome agrees with the vector's expectation.
    pub agrees: bool,
    /// When it does not: what each says.
    pub disagreement: Option<String>,
    /// A vector that withholds a binding the contract computes, or
    /// supplies one unlike what the contract computes from the marking:
    /// [`WITHHELD`] or [`DIFFERS`]. It runs with the computed value.
    pub category: Option<&'static str>,
}

/// A computed binding (clock, view, callback) the vector leaves out.
pub const WITHHELD: &str = "computed binding cannot be withheld";
/// A computed binding (a view, or a value the guard pins) the vector
/// supplies unlike what the contract computes from marking_in.
pub const DIFFERS: &str = "computed binding differs from the marking";

fn kind_of(v: &firing::Violation) -> (String, String) {
    (v.kind.as_str().to_string(), v.at.clone())
}

fn i64_of(v: &Value) -> Option<i64> {
    v.as_i64()
}

/// A Solidity literal for a JSON value of type `t`, in the test contract
/// (`C` is the contract's name, for its struct types).
fn lit(c: &str, s: &Schema, t: &Sol, v: &Value, pre: &mut Vec<String>, n: &mut usize) -> Result<String, String> {
    Ok(match (t, v) {
        (Sol::Uint, Value::Number(x)) => {
            if let Some(i) = x.as_i64() {
                if i < 0 {
                    return Err(format!("{i} has no uint256 encoding"));
                }
                i.to_string()
            } else if let Some(u) = x.as_u64() {
                u.to_string()
            } else {
                return Err(format!("{x} is not an integer"));
            }
        }
        (Sol::U8, Value::Number(x)) => x.to_string(),
        (Sol::Int, Value::Number(x)) => {
            let i = x.as_i64().ok_or_else(|| format!("{x} is not an int64"))?;
            if i == i64::MIN {
                "type(int64).min".into()
            } else {
                format!("int256({i})")
            }
        }
        (Sol::Address, Value::String(x)) if is_address_text(x) => address_lit(x),
        (Sol::Bytes32, Value::String(x)) if is_bytes32_text(x) => bytes32_lit(x),
        (Sol::Bool, Value::Bool(b)) => b.to_string(),
        (Sol::Str, Value::String(x)) => string_lit(x),
        (Sol::Bytes, Value::String(x)) => format!("bytes({})", string_lit(x)),
        (Sol::Struct(name), Value::Object(m)) => {
            let st = s.struct_type(name).ok_or("struct")?;
            for k in m.keys() {
                if !st.fields.iter().any(|f| &f.name == k) {
                    return Err(format!("struct {name} has no field {k}"));
                }
            }
            let mut parts = Vec::new();
            for f in &st.fields {
                let ft = Sol::of_scalar(s, &f.typ)?;
                let fv = match m.get(&f.name) {
                    Some(x) if !x.is_null() => lit(c, s, &ft, x, pre, n)?,
                    _ => zero(&ft),
                };
                parts.push(format!("{}: {fv}", f.name));
            }
            format!("{c}.{name}({{{}}})", parts.join(", "))
        }
        (Sol::Array(e), Value::Array(xs)) => {
            *n += 1;
            let local = format!("arr{n}");
            pre.push(format!("{} memory {local} = new {}[]({});", t.decl(), e.decl(), xs.len()));
            for (i, x) in xs.iter().enumerate() {
                let el = lit(c, s, e, x, pre, n)?;
                pre.push(format!("{local}[{i}] = {el};"));
            }
            local
        }
        (_, Value::Null) => zero(t),
        (t, v) => return Err(format!("{v} is not a {}", t.decl())),
    })
}

fn zero(t: &Sol) -> String {
    match t {
        Sol::Address => "address(0)".into(),
        Sol::Bool => "false".into(),
        Sol::Bytes32 => "bytes32(0)".into(),
        Sol::Str => "\"\"".into(),
        Sol::Bytes => "\"\"".into(),
        Sol::Int => "int256(0)".into(),
        _ => "0".into(),
    }
}

/// A map key, from the marking's string form.
fn key_lit(s: &Schema, key_type: &str, k: &str) -> Result<String, String> {
    let t = Sol::of_scalar(s, key_type)?;
    Ok(match t {
        Sol::Uint => k.to_string(),
        Sol::Int => format!("int256({k})"),
        Sol::Address if is_address_text(k) => address_lit(k),
        Sol::Bytes32 if is_bytes32_text(k) => bytes32_lit(k),
        Sol::Str => string_lit(k),
        Sol::Bool => k.to_string(),
        t => return Err(format!("key {k:?} for {}", t.decl())),
    })
}

/// Every leaf of a place's value: `(keys, value)`.
fn leaves(t: &ValueType, v: &Value, path: &mut Vec<String>, out: &mut Vec<(Vec<String>, Value)>) {
    match t {
        ValueType::Map { elem, .. } => {
            if let Value::Object(m) = v {
                for (k, e) in m {
                    path.push(k.clone());
                    leaves(elem, e, path, out);
                    path.pop();
                }
            }
        }
        ValueType::Scalar(_) => out.push((path.clone(), v.clone())),
    }
}

fn get_path<'a>(m: &'a Marking, place: &str, path: &[String]) -> Option<&'a Value> {
    let mut cur = m.get(place)?;
    for k in path {
        cur = cur.as_object()?.get(k)?;
    }
    Some(cur)
}

/// The value a pinned name takes, as the contract computes it.
fn derive_value(s: &Schema, m: &Marking, b: &Bindings, pin: &Pin) -> Result<Value, String> {
    match pin {
        Pin::Eq(e) => eval::eval_value(e, s, m, b),
        Pin::Fields(fs) => {
            let mut o = serde_json::Map::new();
            for (f, p) in fs {
                let v = match p {
                    Ok(e) => eval::eval_value(e, s, m, b)?,
                    Err(bv) => Value::Bool(*bv),
                };
                o.insert(f.clone(), v);
            }
            Ok(Value::Object(o))
        }
        Pin::Reverse { place, keys, value } => {
            let k = eval::eval_value(&keys[0], s, m, b)?;
            let v = eval::eval_value(value, s, m, b)?;
            let k = match k {
                Value::String(x) => x,
                Value::Number(x) => x.to_string(),
                other => return Err(format!("key {other}")),
            };
            let list = get_path(m, place, &[k]).and_then(Value::as_object);
            let mut hits: Vec<i64> = list
                .map(|l| {
                    l.iter()
                        .filter(|(_, a)| **a == v)
                        .filter_map(|(i, _)| i.parse().ok())
                        .collect()
                })
                .unwrap_or_default();
            hits.sort();
            match hits.as_slice() {
                [] => Ok(json!(0)),
                [one] => Ok(json!(one)),
                _ => Err(format!("{v} is in {place} more than once")),
            }
        }
        Pin::Branches(arms) => {
            for (conds, e) in arms {
                let mut ok = true;
                for c in conds {
                    if eval::eval_guard(c, s, m, b) != Ok(true) {
                        ok = false;
                    }
                }
                if ok {
                    return eval::eval_value(e, s, m, b);
                }
            }
            // No branch holds: the contract leaves the zero value.
            Ok(Value::Null)
        }
    }
}

fn vested(sch: &Value, now: i128) -> i128 {
    let f = |k: &str| sch.get(k).and_then(Value::as_i64).unwrap_or(0) as i128;
    let (total, start, end, revoked) = (f("total"), f("start"), f("end"), f("revokedAt"));
    if revoked != 0 {
        total
    } else if now < start {
        0
    } else if now >= end {
        total
    } else {
        total * (now - start) / (end - start)
    }
}

fn values_equal(a: &Value, b: &Value) -> bool {
    let z = |v: &Value| firing::value::is_zero(v);
    match (a, b) {
        (Value::Null, x) | (x, Value::Null) => z(x),
        (Value::Object(_), Value::Object(_)) => {
            firing::value::canonical_value(a) == firing::value::canonical_value(b)
        }
        (Value::String(x), Value::String(y)) => x.eq_ignore_ascii_case(y),
        _ => a == b,
    }
}

/// Runs `v` against `c` (compiled from `net`): the test, or why not.
pub fn case(c: &Contract, net: &Net, v: &Vector, index: usize) -> Case {
    let test = build(c, net, v, index);
    Case {
        vector: v.clone(),
        test,
    }
}

/// The sender of a call to a net that never reads `caller`.
pub const ANY_SENDER: &str = "0x00000000000000000000000000000000000ca11e";

fn reads_caller(s: &Schema, a: &pflow_tokenmodel::Action) -> bool {
    let in_expr = |e: &str| {
        pflow_tokenmodel::guard::compile(e)
            .ok()
            .flatten()
            .map(|n| pflow_tokenmodel::guard::identifiers(&n).iter().any(|i| i == "caller"))
            .unwrap_or(false)
    };
    !a.access.is_empty()
        || in_expr(&a.guard)
        || a.bindings.iter().any(|b| b.call.contains("caller"))
        || a.event_bindings.as_ref().map(|m| m.values().any(|e| in_expr(e))).unwrap_or(false)
        || s.arcs.iter().any(|x| {
            (x.source == a.id || x.target == a.id)
                && (x.keys.iter().any(|k| k == "caller") || x.value == "caller")
        })
}

fn test_name(v: &Vector, index: usize) -> String {
    let mut s = format!("test_v{index:03}_");
    for ch in v.name.chars() {
        s.push(if ch.is_ascii_alphanumeric() { ch } else { '_' });
    }
    s
}

fn build(c: &Contract, net: &Net, v: &Vector, index: usize) -> Result<Test, String> {
    let s = &c.schema;
    let cn = &c.name;
    let fn_name = test_name(v, index);
    let Some(p) = c.plan(&v.transition) else {
        // A transition the net lacks: the contract has no such function.
        let outcome = Outcome::Reverts {
            kind: "unknown_transition".into(),
            at: v.transition.clone(),
            data: RevertData::Empty,
        };
        let agrees = v.expect.as_ref().map(|(k, a)| k == "unknown_transition" && a == &v.transition).unwrap_or(false);
        let body = format!(
            "        {cn}Probe c = new {cn}Probe({});\n        (bool ok, bytes memory ret) = address(c).call(abi.encodeWithSignature({}));\n        require(!ok && ret.length == 0, \"no such function\");\n",
            ctor_args(c),
            string_lit(&format!("{}()", v.transition))
        );
        return Ok(Test { fn_name, body, outcome, agrees, disagreement: (!agrees).then(|| "the net has no such transition".into()), category: None });
    };
    let a = s.action_by_id(&p.transition).unwrap();
    if let Some((k, at)) = &v.expect {
        if k == "malformed_marking" {
            return Err(format!("malformed_marking at {at}: typed storage can hold no such marking, and a call claims no output"));
        }
        if k == "binding_shadows_state" {
            return Err(format!("binding_shadows_state at {at}: an ABI argument is not a place"));
        }
    }
    let mi = canonical(s, &v.marking_in);
    firing::check_marking(s, &v.marking_in, "in").map_err(|e| format!("marking_in cannot be stored: {e}"))?;

    // Bindings: every one must have a slot.
    let declared: BTreeMap<&str, &super::plan::Declared> =
        p.declared.iter().map(|d| (d.name.as_str(), d)).collect();
    let derived: BTreeMap<&str, &super::plan::Derived> =
        p.derived.iter().map(|d| (d.name.as_str(), d)).collect();
    for k in v.bindings.keys() {
        if k != "caller"
            && !p.params.iter().any(|x| &x.name == k)
            && !declared.contains_key(k.as_str())
            && !derived.contains_key(k.as_str())
        {
            return Err(format!("binding {k} has no ABI slot (an extra or shadowing name)"));
        }
    }
    let caller = match v.bindings.get("caller") {
        Some(Value::String(x)) if is_address_text(x) => x.clone(),
        Some(other) => return Err(format!("caller {other} is not an address")),
        // A net that never reads the caller: any sender will do.
        None if !reads_caller(s, a) => ANY_SENDER.to_string(),
        None => return Err("caller is missing: a call always has a sender".into()),
    };
    let mut pre: Vec<String> = Vec::new();
    let mut nloc = 0usize;
    let mut args = Vec::new();
    for prm in &p.params {
        let val = match v.bindings.get(&prm.name) {
            Some(x) => lit(cn, s, &prm.ty, x, &mut pre, &mut nloc)
                .map_err(|e| format!("parameter {}: {e}", prm.name))?,
            None => match prm.ty {
                // Not in the net: passed through (callback data, a proof,
                // a signature the hook is forced past).
                Sol::Bytes | Sol::U8 | Sol::Bytes32 if ["data", "proof", "v", "r", "s"].contains(&prm.name.as_str()) => zero(&prm.ty),
                _ => return Err(format!("parameter {} is missing: the ABI needs every argument", prm.name)),
            },
        };
        args.push(val);
    }
    // The bindings as the contract sees them: the vector's, with every
    // value the contract computes replaced by what it computes. A vector
    // that withholds one, or supplies one the marking does not give, runs
    // with the computed value and says so (`category`).
    let mut b = v.bindings.clone();
    let mut category: Option<&'static str> = None;
    // Signature and proof evidence travels in the calldata: withheld, the
    // call has no such argument and the ABI decoder refuses it.
    let mut truncate: Option<String> = None;
    for d in &p.declared {
        if matches!(d.how, How::Permit { .. } | How::Verifier { .. }) && !matches!(v.bindings.get(&d.name), Some(Value::Bool(_))) {
            truncate.get_or_insert(d.name.clone());
        }
    }
    // Time.
    let mut now: Option<i128> = None;
    for d in &p.declared {
        if matches!(d.how, How::Clock) {
            match v.bindings.get(&d.name).and_then(i64_of) {
                Some(t) if t >= 0 => now = Some(t as i128),
                Some(t) => return Err(format!("{} = {t}: block time is never negative", d.name)),
                None => category = Some(WITHHELD),
            }
        }
    }
    for d in &p.declared {
        if let How::View(View::Vested { schedules, token }) = &d.how {
            let tok = b.get(token).cloned().unwrap_or(Value::Null);
            let key = match &tok { Value::Number(n) => n.to_string(), Value::String(x) => x.clone(), _ => String::new() };
            let sch = get_path(&mi, schedules, &[key]).cloned().unwrap_or(json!({}));
            let want = v.bindings.get(&d.name).and_then(i64_of);
            if now.is_none() {
                if let Some(w0) = want {
                    now = solve_time(&sch, w0 as i128);
                }
            }
            let got = vested(&sch, now.unwrap_or(1));
            match want {
                None => category = Some(WITHHELD),
                Some(w0) if w0 as i128 != got => category = Some(DIFFERS),
                _ => {}
            }
            b.insert(d.name.clone(), json!(got as i64));
        }
    }
    let now = now.unwrap_or(1);
    for d in &p.declared {
        let given = v.bindings.get(&d.name);
        match &d.how {
            How::Clock => {
                b.insert(d.name.clone(), json!(now as i64));
            }
            How::View(view @ (View::MaxWithdraw { .. } | View::MaxRedeem { .. })) => {
                let (balances, owner) = match view {
                    View::MaxWithdraw { balances, owner, .. } | View::MaxRedeem { balances, owner } => (balances, owner),
                    _ => unreachable!(),
                };
                let o = b.get(owner).and_then(Value::as_str).unwrap_or("").to_ascii_lowercase();
                let bal = get_path(&mi, balances, &[o]).and_then(i64_of).unwrap_or(0) as i128;
                let got = match view {
                    View::MaxWithdraw { supply, assets, .. } => {
                        let ta = mi.get(assets).and_then(i64_of).unwrap_or(0) as i128;
                        let sp = mi.get(supply).and_then(i64_of).unwrap_or(0) as i128;
                        bal * (ta + 1) / (sp + 1)
                    }
                    _ => bal,
                };
                match given.and_then(i64_of) {
                    Some(g) if g as i128 == got => {}
                    Some(_) => category = Some(DIFFERS),
                    None => category = Some(WITHHELD),
                }
                b.insert(d.name.clone(), json!(got as i64));
            }
            How::Callback(cb) => {
                if !matches!(given, Some(Value::Bool(_))) {
                    // No receiver is set up: the callee is an account
                    // with no code.
                    category = Some(WITHHELD);
                    b.insert(d.name.clone(), Value::Bool(cb.eoa_accepts));
                }
            }
            _ => {}
        }
    }

    // Then the values the guard pins, from those.
    for d in &p.derived {
        if let Ok(val) = derive_value(s, &mi, &b, &d.pin) {
            if let Some(given) = v.bindings.get(&d.name) {
                if !values_equal(&val, given) {
                    category = Some(DIFFERS);
                }
            }
            b.insert(d.name.clone(), val);
        }
    }
    // What the contract does.
    let outcome = match &truncate {
        Some(name) => Outcome::Reverts {
            kind: "missing_binding".into(),
            at: name.clone(),
            data: RevertData::Empty,
        },
        None => sol_outcome(c, net, p, &mi, &b, now)?,
    };
    // The vector's own expectation, and whether the contract agrees.
    let (agrees, disagreement) = agreement(v, &outcome);
    let disagreement = disagreement.map(|d| match category {
        Some(cat) => format!("{cat}: {d}"),
        None => d,
    });

    // The test body.
    let mut w = String::new();
    let _ = writeln!(w, "        {cn}Probe c = new {cn}Probe({});", ctor_args(c));
    // marking_in.
    for st in &s.states {
        let Some(val) = mi.get(&st.id) else { continue };
        let t = state_type(st);
        let mut ls = Vec::new();
        leaves(&t, val, &mut Vec::new(), &mut ls);
        for (path, leaf) in ls {
            if firing::value::is_zero(&leaf) {
                continue;
            }
            let keys = keys_lits(s, &t, &path)?;
            let lt = leaf_sol(s, st)?;
            let lv = lit(cn, s, &lt, &leaf, &mut pre, &mut nloc).map_err(|e| format!("marking_in {}: {e}", st.id))?;
            let mut all = keys.clone();
            all.push(lv);
            let _ = writeln!(w, "        c.__set_{}({});", st.id, all.join(", "));
        }
    }
    let _ = writeln!(w, "        vm.warp({now});");
    // Callbacks and hooks.
    for d in &p.declared {
        let Some(Value::Bool(want)) = b.get(&d.name) else { continue };
        let want = *want;
        match &d.how {
            How::Callback(cb) => {
                let target = b.get(&cb.target).and_then(Value::as_str).unwrap_or("");
                if !is_address_text(target) {
                    continue;
                }
                let code = match (cb.eoa_accepts, want) {
                    (true, true) | (false, false) => None,
                    (true, false) => Some("RefusingReceiver"),
                    (false, true) => Some("AcceptingReceiver"),
                };
                if let Some(k) = code {
                    let _ = writeln!(w, "        vm.etch({}, address(new {k}()).code);", address_lit(target));
                }
            }
            How::Permit { .. } | How::Verifier { .. } => {
                let _ = writeln!(w, "        c.__force_binding({}, {want});", string_lit(&d.name));
            }
            _ => {}
        }
    }
    for l in &pre {
        let _ = writeln!(w, "        {l}");
    }
    let call = match &truncate {
        // Without the evidence arguments (v, r, s; a proof).
        Some(_) => {
            let keep: Vec<String> = p
                .params
                .iter()
                .zip(&args)
                .filter(|(x, _)| !["v", "r", "s", "proof"].contains(&x.name.as_str()))
                .map(|(_, a)| a.clone())
                .collect();
            let mut parts = vec![format!("{cn}.{}.selector", p.function)];
            parts.extend(keep);
            format!("abi.encodeWithSelector({})", parts.join(", "))
        }
        None => format!("abi.encodeCall({cn}.{}, ({}))", p.function, args.join(", ")),
    };
    let event = s.event_by_id(&a.event_id);
    if matches!(outcome, Outcome::Fires(_)) && event.is_some() {
        w.push_str("        vm.recordLogs();\n");
    }
    let _ = writeln!(w, "        vm.prank({});", address_lit(&caller));
    let _ = writeln!(w, "        (bool ok, bytes memory ret) = address(c).call({call});");
    match &outcome {
        Outcome::Fires(out) => {
            w.push_str("        if (!ok) _bubble(ret);\n");
            for line in checks(c, p, &mi, out, &b)? {
                let _ = writeln!(w, "        {line}");
            }
            if let Some(e) = event {
                let sig = event_signature(e);
                let _ = writeln!(
                    w,
                    "        _expectLog(address(c), keccak256({}));",
                    string_lit(&sig)
                );
            }
        }
        Outcome::Reverts { data, .. } => {
            w.push_str("        require(!ok, \"expected a revert\");\n");
            match data {
                RevertData::Exact(e) => {
                    let _ = writeln!(w, "        _expectRevertData(ret, {e});");
                }
                RevertData::Selector(sel) => {
                    let _ = writeln!(w, "        _expectSelector(ret, {sel});");
                }
                RevertData::Empty => w.push_str("        require(ret.length == 0, \"expected no revert data\");\n"),
            }
            // Nothing changed.
            for line in checks(c, p, &mi, &mi, &b)? {
                let _ = writeln!(w, "        {line}");
            }
        }
    }
    Ok(Test {
        fn_name,
        body: w,
        outcome,
        agrees,
        disagreement,
        category,
    })
}

/// The event's canonical signature (`Transfer(address,address,uint256)`).
pub fn event_signature(e: &pflow_tokenmodel::schema::Event) -> String {
    format!(
        "{}({})",
        e.id,
        e.parameters
            .iter()
            .map(|p| p.typ.as_str())
            .collect::<Vec<_>>()
            .join(",")
    )
}

fn agreement(v: &Vector, o: &Outcome) -> (bool, Option<String>) {
    match (&v.expect, o) {
        (None, Outcome::Fires(out)) => {
            if markings_equal(&v.marking_out, out) {
                (true, None)
            } else {
                (false, Some("valid, but the vector's marking_out differs from the contract's".into()))
            }
        }
        (Some((k, at)), Outcome::Fires(out)) if k == "marking_mismatch" => {
            let differs = !values_equal(
                v.marking_out.get(at).unwrap_or(&Value::Null),
                out.get(at).unwrap_or(&Value::Null),
            );
            if differs {
                (true, None)
            } else {
                (false, Some(format!("marking_mismatch at {at}, but the contract's {at} equals the claimed one")))
            }
        }
        (Some((k, at)), Outcome::Reverts { kind, at: got_at, .. }) => {
            if k == kind && at == got_at {
                (true, None)
            } else {
                (false, Some(format!("the vector expects {k} at {at}; the contract reverts {kind} at {got_at}")))
            }
        }
        (Some((k, at)), Outcome::Fires(_)) => {
            (false, Some(format!("the vector expects {k} at {at}; the contract fires")))
        }
        (None, Outcome::Reverts { kind, at, .. }) => {
            (false, Some(format!("the vector is valid; the contract reverts {kind} at {at}")))
        }
    }
}

fn markings_equal(a: &Marking, b: &Marking) -> bool {
    let keys: BTreeSet<&String> = a.keys().chain(b.keys()).collect();
    keys.into_iter().all(|k| {
        values_equal(a.get(k).unwrap_or(&Value::Null), b.get(k).unwrap_or(&Value::Null))
    })
}

fn solve_time(sch: &Value, want: i128) -> Option<i128> {
    let f = |k: &str| sch.get(k).and_then(Value::as_i64).unwrap_or(0) as i128;
    let (start, end) = (f("start"), f("end"));
    let mut cands = vec![1, start, end, start - 1, end - 1, start + 1];
    if end > start && f("total") > 0 {
        let total = f("total");
        // The least t with total * (t - start) / (end - start) >= want.
        let span = end - start;
        let t = start + (want * span + total - 1) / total;
        cands.extend([t - 1, t, t + 1]);
    }
    cands.into_iter().filter(|t| *t >= 0).find(|t| vested(sch, *t) == want)
}

fn ctor_args(c: &Contract) -> String {
    c.ctor
        .iter()
        .map(|p| match p.ty {
            Sol::Address => "address(0x1)".to_string(),
            _ => zero(&p.ty),
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn leaf_sol(s: &Schema, st: &pflow_tokenmodel::State) -> Result<Sol, String> {
    if st.is_token() {
        return Ok(Sol::Uint);
    }
    Sol::of_scalar(s, state_type(st).leaf())
}

fn keys_lits(s: &Schema, t: &ValueType, path: &[String]) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    let mut l = t;
    for k in path {
        let ValueType::Map { key, elem } = l else { return Err("too many keys".into()) };
        out.push(key_lit(s, key, k)?);
        l = elem;
    }
    Ok(out)
}

/// The checks after a call: every cell the marking or the arcs name holds
/// what `out` says.
fn checks(c: &Contract, p: &Plan, mi: &Marking, out: &Marking, b: &Bindings) -> Result<Vec<String>, String> {
    let s = &c.schema;
    let cn = &c.name;
    let mut lines = Vec::new();
    for st in &s.states {
        let t = state_type(st);
        let mut paths: BTreeSet<Vec<String>> = BTreeSet::new();
        for m in [mi, out] {
            if let Some(val) = m.get(&st.id) {
                let mut ls = Vec::new();
                leaves(&t, val, &mut Vec::new(), &mut ls);
                paths.extend(ls.into_iter().map(|(p, _)| p));
            }
        }
        if !t.is_map() {
            paths.insert(Vec::new());
        }
        // Cells the transition's arcs touch, from the bindings.
        for arc in s.arcs.iter().filter(|x| {
            (x.source == p.transition && x.target == st.id) || (x.target == p.transition && x.source == st.id)
        }) {
            let mut sets: Vec<Vec<String>> = vec![Vec::new()];
            for k in &arc.keys {
                let vals: Vec<String> = match b.get(k) {
                    Some(Value::Array(xs)) => xs.iter().filter_map(key_text).collect(),
                    Some(x) => key_text(x).into_iter().collect(),
                    None => Vec::new(),
                };
                let mut next = Vec::new();
                for p0 in &sets {
                    for v in &vals {
                        let mut q = p0.clone();
                        q.push(v.clone());
                        next.push(q);
                    }
                }
                sets = next;
            }
            for q in sets {
                if q.len() == arc.keys.len() {
                    paths.insert(q);
                }
            }
        }
        let lt = leaf_sol(s, st)?;
        for path in paths {
            let keys = match keys_lits(s, &t, &path) {
                Ok(k) => k,
                Err(_) => continue,
            };
            let want = get_path(out, &st.id, &path).cloned().unwrap_or(Value::Null);
            let label = string_lit(&format!("{}{}", st.id, path.iter().map(|k| format!("[{k}]")).collect::<String>()));
            let get = format!("c.__get_{}({})", st.id, keys.join(", "));
            match &lt {
                Sol::Struct(name) => {
                    let sdef = s.struct_type(name).unwrap();
                    let _ = cn;
                    lines.push(format!("{{ {cn}.{name} memory v_ = {get};"));
                    for f in &sdef.fields {
                        let ft = Sol::of_scalar(s, &f.typ)?;
                        let fv = want.get(&f.name).cloned().unwrap_or(Value::Null);
                        let mut pre = Vec::new();
                        let mut n = 0;
                        let l = lit(cn, s, &ft, &fv, &mut pre, &mut n)?;
                        lines.push(format!("  require(v_.{} == {l}, {});", f.name, string_lit(&format!("{}{}.{}", st.id, path.iter().map(|k| format!("[{k}]")).collect::<String>(), f.name))));
                    }
                    lines.push("}".into());
                }
                Sol::Str => {
                    let l = match &want {
                        Value::String(x) => string_lit(x),
                        _ => "\"\"".into(),
                    };
                    lines.push(format!("require(keccak256(bytes({get})) == keccak256(bytes({l})), {label});"));
                }
                t => {
                    let mut pre = Vec::new();
                    let mut n = 0;
                    let l = lit(cn, s, t, &want, &mut pre, &mut n)?;
                    lines.push(format!("require({get} == {l}, {label});"));
                }
            }
        }
    }
    Ok(lines)
}

fn key_text(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.to_ascii_lowercase()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

/// The contract's outcome, by the order its functions check things in
/// (`source.rs`): well-formed arguments, token inputs and capacities,
/// access, the guard's live clauses, the effect, then callbacks.
fn sol_outcome(c: &Contract, net: &Net, p: &Plan, mi: &Marking, b: &Bindings, _now: i128) -> Result<Outcome, String> {
    let s = &c.schema;
    let cn = &c.name;
    let reverts = |kind: &str, at: &str, data: RevertData| Outcome::Reverts {
        kind: kind.into(),
        at: at.into(),
        data,
    };
    let pflow = |err: &str, arg: Option<&str>| -> RevertData {
        RevertData::Exact(match arg {
            Some(a) => format!("abi.encodeWithSelector({cn}.{err}.selector, {})", string_lit(a)),
            None => format!("abi.encodeWithSelector({cn}.{err}.selector)"),
        })
    };
    // 1. Arguments within int64.
    for prm in &p.params {
        let bad = match (b.get(&prm.name), &prm.ty) {
            (Some(Value::Number(n)), Sol::Uint) => n.as_i64().is_none(),
            (Some(Value::Array(xs)), Sol::Array(e)) if **e == Sol::Uint => xs.iter().any(|x| x.as_i64().is_none()),
            (Some(Value::Object(m)), Sol::Struct(_)) => m.values().any(|x| x.is_number() && x.as_i64().is_none()),
            _ => false,
        };
        if bad {
            return Ok(reverts("malformed_bindings", &prm.name, pflow("PflowMalformedBindings", Some(&prm.name))));
        }
    }
    // 2. Token inputs, then capacities.
    let tokens = |id: &str| mi.get(id).and_then(Value::as_i64).unwrap_or(0);
    let mut delta: BTreeMap<String, i64> = BTreeMap::new();
    for arc in &s.arcs {
        if arc.target == p.transition {
            if let Some(st) = s.state_by_id(&arc.source).filter(|x| x.is_token()) {
                let (have, w) = (tokens(&st.id), arc.effective_weight());
                if arc.typ == ArcType::Inhibitor {
                    if have >= w {
                        return Ok(reverts("inhibited", &st.id, pflow("PflowInhibited", Some(&st.id))));
                    }
                } else if have < w {
                    return Ok(reverts("insufficient_tokens", &st.id, pflow("PflowInsufficientTokens", Some(&st.id))));
                }
                if !arc.is_read_only() {
                    *delta.entry(st.id.clone()).or_default() -= w;
                }
            }
        }
        if arc.source == p.transition {
            if let Some(st) = s.state_by_id(&arc.target).filter(|x| x.is_token()) {
                *delta.entry(st.id.clone()).or_default() += arc.effective_weight();
            }
        }
    }
    for st in s.states.iter().filter(|x| x.is_token()) {
        let cap = net.capacity.get(&st.id).copied().unwrap_or(st.capacity);
        let after = tokens(&st.id) + delta.get(&st.id).copied().unwrap_or(0);
        if cap > 0 && after > cap {
            return Ok(reverts("capacity_exceeded", &st.id, pflow("PflowCapacityExceeded", Some(&st.id))));
        }
    }
    // 3. Access.
    if let Some(n) = &p.access_node {
        if eval::eval_guard(n, s, mi, b) != Ok(true) {
            let caller = b.get("caller").and_then(Value::as_str).unwrap_or("");
            let data = match &p.access {
                super::plan::AccessCheck::OnlyOwner if s.errors.iter().any(|e| e.id == "OwnableUnauthorizedAccount") => RevertData::Exact(format!(
                    "abi.encodeWithSelector({cn}.OwnableUnauthorizedAccount.selector, {})",
                    address_lit(caller)
                )),
                super::plan::AccessCheck::OnlyRole(_) if s.errors.iter().any(|e| e.id == "AccessControlUnauthorizedAccount") => {
                    // roles[R][caller]: R's value.
                    let role = match n {
                        Node::Index { object, .. } => match object.as_ref() {
                            Node::Index { index, .. } => eval::eval_value(index, s, mi, b).ok(),
                            _ => None,
                        },
                        _ => None,
                    };
                    match role.as_ref().and_then(Value::as_str) {
                        Some(r) if is_bytes32_text(r) => RevertData::Exact(format!(
                            "abi.encodeWithSelector({cn}.AccessControlUnauthorizedAccount.selector, {}, {})",
                            address_lit(caller),
                            bytes32_lit(r)
                        )),
                        _ => RevertData::Selector(format!("{cn}.AccessControlUnauthorizedAccount.selector")),
                    }
                }
                _ => pflow("PflowUnauthorized", None),
            };
            return Ok(reverts("unauthorized", &p.transition, data));
        }
    }
    // 4. A guard the contract cannot run.
    if p.untranslatable.is_some() || p.unsupported.is_some() {
        return Ok(reverts("guard_untranslatable", &p.transition, pflow("PflowGuardUntranslatable", None)));
    }
    // 5. The live clauses, CEL's && over them; the first false names the error.
    let mut g = 1u8;
    let mut first = None;
    for cl in p.clauses.iter().filter(|x| x.deferred.is_none()) {
        let t = match eval::eval_guard(&cl.node, s, mi, b) {
            Ok(true) => 1,
            Ok(false) => 0,
            Err(_) => 2,
        };
        if t == 0 && first.is_none() {
            first = Some(cl);
        }
        g = match (g, t) {
            (0, _) | (_, 0) => 0,
            (2, _) | (_, 2) => 2,
            _ => 1,
        };
    }
    if g == 0 {
        let cl = first.unwrap();
        let data = if cl.error.name == "PflowGuardFalse" {
            RevertData::Exact(format!("abi.encodeWithSelector({cn}.PflowGuardFalse.selector, uint256({}))", cl.index))
        } else {
            RevertData::Selector(format!("{cn}.{}.selector", cl.error.name))
        };
        return Ok(reverts("guard_false", &p.transition, data));
    }
    if g == 2 {
        return Ok(reverts("guard_error", &p.transition, pflow("PflowGuardError", None)));
    }
    // 6. The effect, with every callback assumed to accept.
    let mut sch = s.clone();
    if let Some(a) = sch.actions.iter_mut().find(|a| a.id == p.transition) {
        a.guard.clear();
        a.access.clear();
    }
    let mut b2 = b.clone();
    for d in &p.declared {
        if d.source == BindingSource::Callback {
            b2.insert(d.name.clone(), Value::Bool(true));
        }
    }
    let out = match firing::propose(&sch, &net.capacity, mi, &p.transition, &b2, &Native) {
        Ok(out) => out,
        Err(v) => {
            let (k, at) = kind_of(&v);
            let err = match k.as_str() {
                "underflow" => "PflowUnderflow",
                "overflow" => "PflowOverflow",
                "malformed_bindings" => "PflowMalformedBindings",
                other => return Err(format!("the effect fails with {other} at {at}, which the contract has no check for")),
            };
            return Ok(reverts(&k, &at, pflow(err, Some(&at))));
        }
    };
    // 7. Callbacks.
    for cl in p.clauses.iter().filter(|x| x.deferred.is_some()) {
        let name = cl.deferred.as_ref().unwrap();
        if b.get(name) != Some(&Value::Bool(true)) {
            return Ok(reverts(
                "guard_false",
                &p.transition,
                RevertData::Selector(format!("{cn}.{}.selector", cl.error.name)),
            ));
        }
    }
    let _ = class_of;
    let _ = LeafClass::Bool;
    Ok(Outcome::Fires(out))
}

/// The probe contract: the generated contract with its initial marking
/// skipped, a setter and a getter per place, and binding hooks that a test
/// may force.
pub fn probe(c: &Contract) -> Result<String, String> {
    let s = &c.schema;
    let cn = &c.name;
    let mut b = String::new();
    let decl: Vec<String> = c.ctor.iter().map(|p| format!("{} {}", p.ty.decl(), p.ident)).collect();
    let args: Vec<String> = c.ctor.iter().map(|p| p.ident.clone()).collect();
    let gdecl: Vec<String> = s
        .genesis
        .iter()
        .map(|g| Sol::of_scalar(s, &g.typ).map(|t| format!("{} ", t.decl())))
        .collect::<Result<_, _>>()?;
    let _ = writeln!(b, "contract {cn}Probe is {cn} {{");
    let _ = writeln!(b, "    constructor({}) {cn}({}) {{}}\n", decl.join(", "), args.join(", "));
    let _ = writeln!(b, "    function _init({}) internal override {{}}\n", gdecl.iter().map(|x| x.trim_end().to_string()).collect::<Vec<_>>().join(", "));
    for st in &s.states {
        let t = state_type(st);
        let mut keys = Vec::new();
        let mut l = &t;
        while let ValueType::Map { key, elem } = l {
            keys.push(Sol::of_scalar(s, key)?);
            l = elem;
        }
        let leaf = leaf_sol(s, st)?;
        let kd: Vec<String> = keys.iter().enumerate().map(|(i, k)| format!("{} k{i}", k.param().replace(" calldata", " calldata"))).collect();
        let acc: String = (0..keys.len()).map(|i| format!("[k{i}]")).collect();
        let sp = super::expr::storage(&st.id);
        let mut set_params = kd.clone();
        set_params.push(format!("{} v", leaf.param()));
        let body = if c.indexed.contains(&st.id) && keys.len() == 2 {
            "_write_".to_string() + &st.id + "(k0, k1, v);"
        } else {
            format!("{sp}{acc} = v;")
        };
        let _ = writeln!(b, "    function __set_{}({}) external {{ {body} }}", st.id, set_params.join(", "));
        let _ = writeln!(
            b,
            "    function __get_{}({}) external view returns ({}) {{ return {sp}{acc}; }}",
            st.id,
            kd.join(", "),
            leaf.local()
        );
    }
    if !c.hooks.is_empty() {
        b.push_str("\n    mapping(bytes32 => uint8) internal __force;\n");
        b.push_str("    function __force_binding(string calldata name, bool v) external { __force[keccak256(bytes(name))] = v ? 2 : 1; }\n");
        for h in &c.hooks {
            let _ = writeln!(
                b,
                "    function _bind_{}({}) internal view override returns (bool) {{\n        uint8 f_ = __force[keccak256({})];\n        if (f_ != 0) return f_ == 2;\n        return super._bind_{}({});\n    }}",
                h.binding,
                h.decl,
                string_lit(&h.binding),
                h.binding,
                h.args
            );
        }
    }
    b.push_str("}\n");
    Ok(b)
}

/// The cheatcodes and helpers every test file declares (no forge-std).
pub const TEST_PRELUDE: &str = r#"interface Vm {
    struct Log {
        bytes32[] topics;
        bytes data;
        address emitter;
    }
    function prank(address) external;
    function warp(uint256) external;
    function etch(address, bytes calldata) external;
    function recordLogs() external;
    function getRecordedLogs() external returns (Log[] memory);
}

/// Accepts every receiver hook (ERC-721, ERC-1155, ERC-1363).
contract AcceptingReceiver {
    function onERC721Received(address, address, uint256, bytes calldata) external pure returns (bytes4) {
        return 0x150b7a02;
    }
    function onERC1155Received(address, address, uint256, uint256, bytes calldata) external pure returns (bytes4) {
        return 0xf23a6e61;
    }
    function onERC1155BatchReceived(address, address, uint256[] calldata, uint256[] calldata, bytes calldata) external pure returns (bytes4) {
        return 0xbc197c81;
    }
    function onTransferReceived(address, address, uint256, bytes calldata) external pure returns (bytes4) {
        return 0x88a7ca5c;
    }
    function onApprovalReceived(address, uint256, bytes calldata) external pure returns (bytes4) {
        return 0x7b04a2d0;
    }
}

/// Refuses every receiver hook: a wrong magic value.
contract RefusingReceiver {
    function onERC721Received(address, address, uint256, bytes calldata) external pure returns (bytes4) {
        return 0xdeadbeef;
    }
    function onERC1155Received(address, address, uint256, uint256, bytes calldata) external pure returns (bytes4) {
        return 0xdeadbeef;
    }
    function onERC1155BatchReceived(address, address, uint256[] calldata, uint256[] calldata, bytes calldata) external pure returns (bytes4) {
        return 0xdeadbeef;
    }
    function onTransferReceived(address, address, uint256, bytes calldata) external pure returns (bytes4) {
        return 0xdeadbeef;
    }
    function onApprovalReceived(address, uint256, bytes calldata) external pure returns (bytes4) {
        return 0xdeadbeef;
    }
}

abstract contract VectorTest {
    Vm internal constant vm = Vm(address(uint160(uint256(keccak256("hevm cheat code")))));

    function _bubble(bytes memory ret) internal pure {
        assembly {
            revert(add(ret, 32), mload(ret))
        }
    }

    function _expectRevertData(bytes memory ret, bytes memory want) internal pure {
        if (keccak256(ret) != keccak256(want)) _bubble(ret);
    }

    function _expectSelector(bytes memory ret, bytes4 want) internal pure {
        if (ret.length < 4 || bytes4(ret) != want) _bubble(ret);
    }

    function _expectLog(address emitter, bytes32 topic0) internal {
        Vm.Log[] memory logs = vm.getRecordedLogs();
        for (uint256 i = 0; i < logs.length; ++i) {
            if (logs[i].emitter == emitter && logs[i].topics.length > 0 && logs[i].topics[0] == topic0) return;
        }
        revert("the transition's event was not emitted");
    }
}
"#;

/// The test file for one contract and its cases.
pub fn test_file(c: &Contract, import: &str, cases: &[Case]) -> Result<String, String> {
    let mut b = String::from("// SPDX-License-Identifier: MIT\npragma solidity ^0.8.20;\n\n");
    let _ = writeln!(b, "import \"{import}\";\n");
    b.push_str(TEST_PRELUDE);
    b.push('\n');
    b.push_str(&probe(c)?);
    b.push('\n');
    let _ = writeln!(b, "contract {}VectorsTest is VectorTest {{", c.name);
    for cs in cases {
        if let Ok(t) = &cs.test {
            let _ = writeln!(b, "    // {} {}: {}", cs.vector.suite, cs.vector.name, cs.vector.expect_label());
            let _ = writeln!(b, "    function {}() public {{\n{}    }}\n", t.fn_name, t.body);
        }
    }
    b.push_str("}\n");
    Ok(b)
}

/// Vectors from seeded walks of a standard: for every transition, its first
/// valid firing and the first firing of each violation kind the walk meets.
pub fn walk_vectors(std: &pflow_tokenmodel::standards::Standard, seeds: u64) -> Vec<Vector> {
    use pflow_tokenmodel::standards::walk;
    let mut seen: BTreeSet<(String, String)> = BTreeSet::new();
    let mut out = Vec::new();
    for seed in 1..=seeds {
        walk::walk(std, seed, walk::steps_for(std), &mut |_rt, step| {
            let label = match step.result {
                Ok(()) => "valid".to_string(),
                Err(v) => v.kind.as_str().to_string(),
            };
            if !seen.insert((step.action.to_string(), label.clone())) {
                return;
            }
            out.push(Vector {
                suite: "pflow-solidity/walk".into(),
                name: format!("{}/{}/{label}", std.name(), step.action),
                net: std.id.clone(),
                transition: step.action.to_string(),
                bindings: step.bindings.clone(),
                marking_in: step.before.clone(),
                marking_out: step.after.clone(),
                expect: step.result.as_ref().err().map(kind_of),
            });
        });
    }
    out
}
