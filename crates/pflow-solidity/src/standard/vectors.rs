//! pflow-cel's conformance vectors (v5) as Foundry tests of the generated
//! contracts.
//!
//! Each vector of a `pflow/*` net becomes one test: deploy the harness with
//! the walks' genesis arguments, load `marking_in` into storage (every
//! place the vector or the genesis marking holds), fire the transition
//! through the harness with the vector's bindings, then require what the
//! net requires: on a valid firing the output marking in storage and the
//! declared event; on an invalid one the revert the violation maps to
//! (`unauthorized` to OZ's access error, `guard_false` to the failing
//! clause's custom error with its arguments, or `PflowGuardFalse(n)` when
//! the net maps none, `underflow` / `overflow` / `guard_error` /
//! `insufficient_tokens` to the `Pflow*` errors). A `marking_mismatch`
//! vector fires validly and the storage must differ from the tampered
//! output where the vector says.
//!
//! The contract computes some bindings itself, and a vector cannot always
//! say the same thing to it:
//!
//! - `clock`: the test warps to the vector's `now`;
//! - `view`: computed from the loaded marking (`maxWithdraw(owner)`,
//!   `vestedPayout(tokenId)` at the block time). For `vestedPayout` without
//!   a clock binding the test warps to a block time at which the contract
//!   computes the vector's value, when there is one;
//! - `callback`, `signature`, `verifier`: the harness takes the verdict as
//!   an argument (it stands in for the receiver, the signer and the
//!   verifier).
//!
//! When the computed binding differs from the vector's and the outcome
//! changes, the vector is a known disagreement: its test checks the
//! contract against the net under the computed binding instead, and the
//! vector must be listed in [`KNOWN_DISAGREEMENTS`] (a test fails on an
//! unlisted disagreement and on a listed vector that agrees). A vector
//! whose `not_a_call` classes include one Solidity cannot express
//! ([`NOT_A_CALL`]) is no contract call at all: [`Class::Inapplicable`].

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use pflow_tokenmodel::acl;
use pflow_tokenmodel::firing::{
    self, eval, value::state_type, Bindings, Kind, Marking, Native, Net,
};
use pflow_tokenmodel::guard::{self, Node};
use pflow_tokenmodel::schema::BindingSource;
use serde_json::Value;

use super::plan::{keys_and_leaf, prefixed, ActionPlan};
use super::{addr_lit, bytes32_lit, Contract};

/// pflow-cel's conformance vectors (v6).
///
/// `testdata/conformance.json` is a symlink to pflow-cel's file, so this
/// repository holds the vectors once, and `cargo package` follows the link,
/// so the published crate carries them itself. `tests/vectors_source.rs`
/// fails when the two are not the same bytes.
pub const CONFORMANCE_JSON: &str = include_str!("../../testdata/conformance.json");

/// The suite the vectors come from, as a manifest names it, before its
/// version ([`suite`]).
pub const SUITE_NAME: &str = "pflow-cel/conformance.json";

/// The suite label every manifest gives a vector of [`CONFORMANCE_JSON`]:
/// [`SUITE_NAME`] `@` the file's own top-level `version`
/// (`pflow-cel/conformance.json@6`). Read off the pinned file, so it moves
/// with it; pflow-solidity's and pflow-cel's manifests both use it.
pub fn suite() -> &'static str {
    static SUITE: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    SUITE.get_or_init(|| {
        let v = doc()["version"]
            .as_u64()
            .expect("conformance.json has an integer top-level version");
        format!("{SUITE_NAME}@{v}")
    })
}

/// The sha256 conformance v6 pins.
pub const CONFORMANCE_SHA256: &str =
    "6b276b4b42dba30fae6e6e90dd75993dd3f214cbb8acec53c393c327a7d52f8d";

/// Vectors whose outcome differs on the contract, with the reason: a
/// vector whose `view` binding is not what the contract computes from its
/// marking. Since v3 the generator computes every view binding with
/// `pflow_tokenmodel::standards::reference`, so the list is empty (v2 had
/// `Combined/vaultWithdraw/underflow` and `ERC5725/revoke/valid`, whose
/// bindings were drawn at random). A test fails if a vector here agrees,
/// or one not here disagrees.
pub const KNOWN_DISAGREEMENTS: &[(&str, &str)] = &[];

/// The "not a call" classes (conformance v4+ `not_a_call`, described in the
/// file's `not_a_call_classes`) a Solidity call cannot express: an ABI call
/// carries every argument and the contract computes or is handed each
/// declared binding (`missing_binding`); a `uint256` argument is never
/// negative (`negative_uint`); storage holds only well-typed values
/// (`malformed_marking`). The other classes are calls here: `vm.prank`
/// takes the zero address, `vm.warp` any `uint256` time, and a struct
/// literal writes an omitted field as zero.
pub const NOT_A_CALL: &[&str] = &["missing_binding", "negative_uint", "malformed_marking"];

/// How a vector stands against the contract.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Class {
    /// The contract does what the vector says.
    Agree,
    /// The contract's computed binding changes the outcome (reason).
    KnownDisagreement(String),
    /// No contract call can express it: the vector's first `not_a_call`
    /// class in [`NOT_A_CALL`].
    Inapplicable(String),
}

/// What a firing comes to.
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    Valid(Marking),
    /// The violation kind and, for `guard_false`, the failing clause.
    Invalid {
        kind: Kind,
        clause: Option<usize>,
    },
}

impl Outcome {
    pub fn label(&self) -> String {
        match self {
            Outcome::Valid(_) => "valid".into(),
            Outcome::Invalid { kind, .. } => kind.as_str().into(),
        }
    }

    /// The same outcome: the same output marking, or the same violation
    /// and, for `guard_false`, the same failing clause (so the same
    /// custom error). Comparing the kind alone let a contract name a later
    /// clause than the net's first failing one (conformance v5, E7).
    fn same(&self, other: &Outcome) -> bool {
        match (self, other) {
            (Outcome::Valid(a), Outcome::Valid(b)) => a == b,
            (
                Outcome::Invalid {
                    kind: a,
                    clause: ca,
                },
                Outcome::Invalid {
                    kind: b,
                    clause: cb,
                },
            ) => a == b && (*a != Kind::GuardFalse || ca == cb),
            _ => false,
        }
    }
}

/// One vector against one contract.
#[derive(Debug, Clone)]
pub struct VectorPlan {
    pub name: String,
    pub net: String,
    pub transition: String,
    /// What the vector expects (`valid` or the violation).
    pub expect: String,
    /// The block time the test warps to.
    pub warp: Option<i64>,
    /// The bindings the contract sees.
    pub bindings: Bindings,
    pub marking_in: Marking,
    /// The tampered output of a `marking_mismatch` vector, and where.
    pub mismatch: Option<(Marking, String)>,
    /// What the contract does.
    pub contract: Outcome,
    pub class: Class,
}

fn doc() -> Value {
    serde_json::from_str(CONFORMANCE_JSON).expect("conformance.json")
}

/// The instantiated net a vector names, from the vectors' own `nets`.
pub fn net_of(doc: &Value, net: &str) -> Option<Net> {
    serde_json::from_value(doc["nets"][net].clone()).ok()
}

fn obj(v: &Value) -> Marking {
    serde_json::from_value(v.clone()).unwrap_or_default()
}

fn int(v: Option<&Value>) -> i128 {
    v.and_then(Value::as_i64).unwrap_or(0) as i128
}

fn get<'a>(m: &'a Marking, place: &str, key: &str) -> Option<&'a Value> {
    m.get(place)?.get(key)
}

/// `vestedPayout` over a schedule at time `t`, as the contract computes it.
fn payout(s: Option<&Value>, t: i128) -> i128 {
    let f = |n: &str| int(s.and_then(|s| s.get(n)));
    let (total, start, end, revoked) = (f("total"), f("start"), f("end"), f("revokedAt"));
    if revoked != 0 {
        total
    } else if t < start {
        0
    } else if t >= end {
        total
    } else {
        total * (t - start) / (end - start)
    }
}

/// Plans every `pflow/*` vector for `contract`.
pub fn plan_all(contract: &Contract) -> Vec<VectorPlan> {
    plan_all_in(contract, &doc())
}

/// [`plan_all`] over the vectors `doc`, a conformance file or one net's
/// slice of it (Bazel's per-standard targets, docs/bazel.md).
pub fn plan_all_in(contract: &Contract, doc: &Value) -> Vec<VectorPlan> {
    let Some(net) = net_of(doc, &contract.net) else {
        return Vec::new();
    };
    doc["firings"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|x| x["net"].as_str() == Some(contract.net.as_str()))
        .map(|x| plan_one(contract, &net, x))
        .collect()
}

pub(super) fn plan_one(contract: &Contract, net: &Net, x: &Value) -> VectorPlan {
    let s = &net.schema;
    let name = x["name"].as_str().unwrap().to_string();
    let t = x["transition"].as_str().unwrap().to_string();
    let m_in = firing::canonical(s, &obj(&x["marking_in"]));
    let b = obj(&x["bindings"]);
    let e = &x["expect"];
    let expect = if e["valid"].as_bool() == Some(true) {
        "valid".to_string()
    } else {
        e["violation"].as_str().unwrap_or("").to_string()
    };
    let p = contract.plan(&t).expect("a transition of the net");
    let mut out = VectorPlan {
        name: name.clone(),
        net: contract.net.clone(),
        transition: t.clone(),
        expect: expect.clone(),
        warp: None,
        bindings: b.clone(),
        marking_in: m_in.clone(),
        mismatch: None,
        contract: Outcome::Invalid {
            kind: Kind::MissingBinding,
            clause: None,
        },
        class: Class::Agree,
    };
    let classes = x["not_a_call"].as_array().cloned().unwrap_or_default();
    if let Some(c) = classes
        .iter()
        .filter_map(Value::as_str)
        .find(|c| NOT_A_CALL.contains(c))
    {
        out.class = Class::Inapplicable(c.to_string());
        return out;
    }
    if expect == "marking_mismatch" {
        out.mismatch = Some((
            obj(&x["marking_out"]),
            e["at"].as_str().unwrap_or("").to_string(),
        ));
    }

    // The bindings the contract sees.
    let mut bc = b.clone();
    if let Some(c) = &p.clock {
        out.warp = b.get(&c.net).and_then(Value::as_i64);
    }
    for v in &p.views {
        let arg = |i: usize| -> String {
            match v.args.get(i).and_then(|a| b.get(a)) {
                Some(Value::String(s)) => s.clone(),
                Some(Value::Number(n)) => n.to_string(),
                _ => String::new(),
            }
        };
        let px = |n: &str| prefixed(&p.prefix, n);
        let computed: i128 = match v.func.as_str() {
            "maxWithdraw" => {
                let bal = int(get(&m_in, &px("balances"), &arg(0)));
                let ta = int(m_in.get(&px("totalAssets")));
                let ts = int(m_in.get(&px("totalSupply")));
                bal * (ta + 1) / (ts + 1)
            }
            "maxRedeem" => int(get(&m_in, &px("balances"), &arg(0))),
            "vestedPayout" => {
                let sc = get(&m_in, &px("schedules"), &arg(0));
                let want = int(b.get(&v.var.net));
                let t = match out.warp {
                    Some(t) => t as i128,
                    None => {
                        // The earliest block time at which the contract
                        // computes the vector's value, if any.
                        let hi = int(sc.and_then(|s| s.get("end"))).max(1);
                        let (mut lo, mut up) = (0i128, hi);
                        while lo < up {
                            let mid = (lo + up) / 2;
                            if payout(sc, mid) >= want {
                                up = mid;
                            } else {
                                lo = mid + 1;
                            }
                        }
                        let t = if payout(sc, lo) == want { lo } else { 0 };
                        out.warp = Some(t as i64);
                        t
                    }
                };
                payout(sc, t)
            }
            _ => unreachable!("plan refuses other views"),
        };
        bc.insert(v.var.net.clone(), Value::from(computed as i64));
    }
    out.bindings = bc.clone();

    let reference = net_outcome(net, &m_in, &t, &b);
    out.contract = contract_model(net, p, &m_in, &t, &bc);
    out.class = if out.contract.same(&reference) {
        Class::Agree
    } else {
        Class::KnownDisagreement(format!(
            "computed binding differs from the marking: the net says {} with the vector's bindings, {} with the contract's",
            reference.label(),
            out.contract.label()
        ))
    };
    out
}

/// What the net says, with the failing clause of a `guard_false`.
fn net_outcome(net: &Net, m: &Marking, t: &str, b: &Bindings) -> Outcome {
    let r = firing::propose_firing(net, m, t, b, &Native);
    let gf = matches!(&r, Err(v) if v.kind == Kind::GuardFalse);
    let mut o = outcome_of(r);
    if gf {
        let s = &net.schema;
        let n = s
            .action_by_id(t)
            .and_then(|a| acl::action_guard(s, a).ok().flatten())
            .and_then(|g| firing::failing_clause(s, &g, &firing::canonical(s, m), b, &Native));
        if let Outcome::Invalid { clause, .. } = &mut o {
            *clause = n;
        }
    }
    o
}

fn outcome_of(r: Result<Marking, firing::Violation>) -> Outcome {
    match r {
        Ok(m) => Outcome::Valid(m),
        Err(v) => Outcome::Invalid {
            kind: v.kind,
            clause: None,
        },
    }
}

/// What the generated contract does: the firing rule's checks, with the
/// guard clause by clause in order (a Solidity `if` per clause). In a
/// transition whose clauses read a receiver hook's answer, `_pflow_<t>`
/// reverts at a failing clause before the hook's; a failing clause after
/// it, or a failing effect, is handed to `_pflow_<t>_after`, which checks
/// the hook's clauses first (the hook is asked after `_pflow_<t>`
/// returns), so the error is the net's first failing clause.
pub fn contract_model(net: &Net, p: &ActionPlan, m: &Marking, t: &str, b: &Bindings) -> Outcome {
    let s = &net.schema;
    let mut forced = b.clone();
    for c in &p.callbacks {
        forced.insert(c.var.net.clone(), Value::Bool(true));
    }
    let r = firing::propose_firing(net, m, t, &forced, &Native);
    if let Err(v) = &r {
        if !matches!(
            v.kind,
            Kind::GuardFalse
                | Kind::GuardError
                | Kind::Underflow
                | Kind::Overflow
                | Kind::MarkingMismatch
        ) {
            return outcome_of(r);
        }
    }
    let clause = |c: &super::plan::Clause, b: &Bindings| -> Result<bool, String> {
        let d = acl::desugar(&c.node, s).map_err(|e| e.to_string())?;
        eval::eval_guard(&d, s, m, b)
    };
    // The hook's first clause: the clauses from it on are named in
    // `_pflow_<t>_after`.
    let hook = p
        .clauses
        .iter()
        .filter(|c| c.deferred)
        .map(|c| c.index)
        .min();
    let mut late: Option<Outcome> = None;
    for c in p.clauses.iter().filter(|c| !c.deferred) {
        let o = match clause(c, &forced) {
            Ok(true) => continue,
            Ok(false) => Outcome::Invalid {
                kind: Kind::GuardFalse,
                clause: Some(c.index),
            },
            // A clause that errs reverts where it is evaluated.
            Err(_) => {
                return Outcome::Invalid {
                    kind: Kind::GuardError,
                    clause: Some(c.index),
                }
            }
        };
        if hook.is_some_and(|h| c.index > h) {
            late = Some(o);
            break;
        }
        return o;
    }
    let mut after = None;
    if late.is_none() {
        match r {
            Ok(m) => after = Some(Outcome::Valid(m)),
            Err(v) if matches!(v.kind, Kind::Underflow | Kind::Overflow) => {
                if hook.is_none() {
                    return outcome_of(Err(v));
                }
                late = Some(outcome_of(Err(v)));
            }
            Err(v) => panic!("{t}: every clause holds clause by clause, yet the net says {v}"),
        }
    }
    // `_pflow_<t>_after`: from the hook's clause on, in guard order.
    for c in p
        .clauses
        .iter()
        .filter(|c| hook.is_some_and(|h| c.index >= h))
    {
        if c.deferred {
            if clause(c, b) != Ok(true) {
                return Outcome::Invalid {
                    kind: Kind::GuardFalse,
                    clause: Some(c.index),
                };
            }
        } else if let Some(Outcome::Invalid {
            clause: Some(i), ..
        }) = &late
        {
            if *i == c.index {
                return late.unwrap();
            }
        }
    }
    match late {
        Some(o) => o,
        None => after.expect("valid"),
    }
}

// ------------------------------------------------------------- Solidity

/// A JSON value as a Solidity literal of type `ty`.
pub fn lit(v: &Value, ty: &str, contract: &str, schema: &pflow_tokenmodel::Schema) -> String {
    match (ty, v) {
        ("address", Value::String(s)) => addr_lit(s),
        ("address", _) => "address(0)".into(),
        ("bytes32", Value::String(s)) => bytes32_lit(s),
        ("bytes32", _) => "bytes32(0)".into(),
        ("bool", Value::Bool(b)) => b.to_string(),
        ("string", Value::String(s)) => format!("{s:?}"),
        ("string", _) => "\"\"".into(),
        ("bool", _) => "false".into(),
        (t, v) if schema.struct_type(t).is_some() => {
            let st = schema.struct_type(t).unwrap();
            let fs: Vec<String> = st
                .fields
                .iter()
                .map(|f| {
                    let fv = v.get(&f.name).cloned().unwrap_or(Value::Null);
                    format!(
                        "{}: {}",
                        f.name,
                        lit(&fv, &super::plan::sol_scalar(&f.typ), contract, schema)
                    )
                })
                .collect();
            format!("{contract}.{t}({{{}}})", fs.join(", "))
        }
        (_, Value::Number(n)) => n.to_string(),
        (_, Value::String(s)) => s.clone(),
        (_, Value::Bool(b)) => {
            if *b {
                "1".into()
            } else {
                "0".into()
            }
        }
        _ => "0".into(),
    }
}

/// Every (keys, leaf) of a place's value.
fn flatten(v: &Value, depth: usize, keys: &mut Vec<String>, out: &mut Vec<(Vec<String>, Value)>) {
    if depth == 0 {
        out.push((keys.clone(), v.clone()));
        return;
    }
    if let Value::Object(m) = v {
        for (k, e) in m {
            keys.push(k.clone());
            flatten(e, depth - 1, keys, out);
            keys.pop();
        }
    }
}

pub(super) fn slots(s: &pflow_tokenmodel::Schema, m: &Marking) -> BTreeMap<(String, Vec<String>), Value> {
    let mut out = BTreeMap::new();
    for st in &s.states {
        let t = state_type(st);
        let Some(v) = m.get(&st.id) else { continue };
        let mut flat = Vec::new();
        flatten(v, t.depth(), &mut Vec::new(), &mut flat);
        for (k, leaf) in flat {
            out.insert((st.id.clone(), k), leaf);
        }
    }
    out
}

pub(super) fn ident(s: &str) -> String {
    s.chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect()
}

/// The genesis marking of the instantiated net.
pub fn genesis(net: &Net) -> Marking {
    let m: Marking = net
        .schema
        .states
        .iter()
        .filter_map(|st| st.initial.clone().map(|v| (st.id.clone(), v)))
        .collect();
    firing::canonical(&net.schema, &m)
}

pub(super) struct Arr {
    pub(super) pre: String,
    pub(super) n: usize,
}

impl Arr {
    /// A literal for `v` of type `ty`, declaring an array first if needed.
    pub(super) fn arg(
        &mut self,
        v: &Value,
        ty: &str,
        contract: &str,
        schema: &pflow_tokenmodel::Schema,
    ) -> String {
        if let Some(elem) = ty.strip_suffix("[]") {
            let items = v.as_array().cloned().unwrap_or_default();
            let name = format!("arr{}", self.n);
            self.n += 1;
            let _ = writeln!(
                self.pre,
                "        {elem}[] memory {name} = new {elem}[]({});",
                items.len()
            );
            for (i, e) in items.iter().enumerate() {
                let _ = writeln!(
                    self.pre,
                    "        {name}[{i}] = {};",
                    lit(e, elem, contract, schema)
                );
            }
            name
        } else {
            lit(v, ty, contract, schema)
        }
    }
}

/// The revert a contract outcome expects, as the argument of
/// `vm.expectRevert`: the exact revert data.
pub(super) fn expected_revert(
    c: &Contract,
    p: &ActionPlan,
    v: &VectorPlan,
    schema: &pflow_tokenmodel::Schema,
) -> String {
    let h = c.name.clone();
    let Outcome::Invalid { kind, clause } = &v.contract else {
        unreachable!()
    };
    let caller = lit(
        v.bindings.get("caller").unwrap_or(&Value::Null),
        "address",
        &h,
        schema,
    );
    match kind {
        Kind::Unauthorized => match &p.access {
            acl::Access::OnlyOwner => {
                format!("abi.encodeWithSelector({h}.OwnableUnauthorizedAccount.selector, {caller})")
            }
            acl::Access::OnlyRole(r) => {
                let role = eval_expr(r, schema, &v.marking_in, &v.bindings);
                format!(
                    "abi.encodeWithSelector({h}.AccessControlUnauthorizedAccount.selector, {caller}, {})",
                    lit(&role, "bytes32", &h, schema)
                )
            }
            acl::Access::Anyone => unreachable!("unauthorized without a modifier"),
        },
        Kind::GuardFalse => {
            let cl = p
                .clauses
                .iter()
                .find(|x| Some(x.index) == *clause)
                .expect("clause");
            match &cl.oz {
                None => format!(
                    "abi.encodeWithSelector({h}.PflowGuardFalse.selector, uint256({}))",
                    cl.index
                ),
                Some(e) => {
                    // OZ's error, its arguments over the input marking and
                    // the bindings the contract sees.
                    let decl = schema
                        .errors
                        .iter()
                        .find(|d| d.id == e.error)
                        .expect("a declared error");
                    let mut args = vec![format!("{h}.{}.selector", e.error)];
                    for (a, prm) in e.args.iter().zip(&decl.parameters) {
                        let node = guard::parse(a).expect("an error argument");
                        let val = eval_expr(&node, schema, &v.marking_in, &v.bindings);
                        let val = match (&val, prm.typ.as_str()) {
                            (Value::Null, t) if t.starts_with("uint") => Value::from(0),
                            _ => val,
                        };
                        args.push(format!("{}({})", prm.typ, lit(&val, &prm.typ, &h, schema)));
                    }
                    format!("abi.encodeWithSelector({})", args.join(", "))
                }
            }
        }
        Kind::GuardError => format!("abi.encodeWithSelector({h}.PflowGuardError.selector)"),
        Kind::Underflow => format!("abi.encodeWithSelector({h}.PflowUnderflow.selector)"),
        Kind::Overflow => format!("abi.encodeWithSelector({h}.PflowOverflow.selector)"),
        Kind::InsufficientTokens => {
            format!("abi.encodeWithSelector({h}.PflowInsufficientTokens.selector)")
        }
        Kind::Inhibited => format!("abi.encodeWithSelector({h}.PflowInhibited.selector)"),
        Kind::CapacityExceeded => {
            format!("abi.encodeWithSelector({h}.PflowCapacityExceeded.selector)")
        }
        k => panic!("{}: no revert for {k}", p.action),
    }
}

/// The Foundry test file for `contract`'s vectors, and the plans.
pub fn test_file(contract: &Contract) -> (String, Vec<VectorPlan>) {
    let source = format!("v5, sha256 {CONFORMANCE_SHA256}");
    test_file_in(contract, &doc(), &source)
}

/// [`test_file`] over the vectors `doc`, a conformance file or one net's
/// slice of it. `source` names them in the file's header comment (the
/// whole file's pin, or which slice), which is the only difference it makes.
pub fn test_file_in(contract: &Contract, doc: &Value, source: &str) -> (String, Vec<VectorPlan>) {
    let plans = plan_all_in(contract, doc);
    let Some(net) = net_of(doc, &contract.net) else {
        return (String::new(), plans);
    };
    let s = &net.schema;
    let n = &contract.name;
    let h = format!("{n}Harness");
    let mut f = String::new();
    let _ = writeln!(f, "// SPDX-License-Identifier: MIT");
    let _ = writeln!(
        f,
        "// Generated by pflow-solidity: pflow-cel's conformance vectors ({source})"
    );
    let _ = writeln!(
        f,
        "// for {}, one test each. Do not edit; regenerate.",
        contract.net
    );
    let _ = writeln!(f, "pragma solidity ^0.8.20;\n");
    let _ = writeln!(f, "import \"./{h}.sol\";\n");
    f.push_str(VM_INTERFACE);
    let _ = writeln!(f, "contract {n}ConformanceTest {{");
    f.push_str(
        "    Vm constant vm = Vm(address(uint160(uint256(keccak256(\"hevm cheat code\")))));\n\n",
    );
    for e in &s.events {
        let ps: Vec<String> = e
            .parameters
            .iter()
            .map(|p| {
                format!(
                    "{}{} {}",
                    p.typ,
                    if p.indexed { " indexed" } else { "" },
                    p.name
                )
            })
            .collect();
        let _ = writeln!(f, "    event {}({});", e.id, ps.join(", "));
    }
    let gargs = pflow_tokenmodel::standards::walk::genesis_args();
    let cargs: Vec<String> = contract
        .constructor
        .iter()
        .map(|(name, ty)| match gargs.get(name) {
            Some(v) => lit(v, ty, n, s),
            None => "address(0)".into(),
        })
        .collect();
    let _ = writeln!(
        f,
        "\n    function deploy() internal returns ({h} h) {{\n        h = new {h}({});\n    }}",
        cargs.join(", ")
    );
    let gen = genesis(&net);
    let gen_slots = slots(s, &gen);
    for (i, v) in plans.iter().enumerate() {
        let _ = writeln!(
            f,
            "\n    // {} ({}): expects {}",
            v.name, v.transition, v.expect
        );
        match &v.class {
            Class::Inapplicable(class) => {
                let _ = writeln!(f, "    // not a contract call: {class}");
                continue;
            }
            Class::KnownDisagreement(why) => {
                let _ = writeln!(f, "    // known disagreement: {why}; the test holds the contract to the net under the contract's binding");
            }
            Class::Agree => {}
        }
        let p = contract.plan(&v.transition).unwrap();
        let _ = writeln!(f, "    function test_{i:03}_{}() public {{", ident(&v.name));
        f.push_str(&format!("        {h} h = deploy();\n"));
        // Load the marking: the vector's, and zero where genesis put something it lacks.
        let in_slots = slots(s, &v.marking_in);
        let mut keys: BTreeSet<(String, Vec<String>)> = gen_slots.keys().cloned().collect();
        keys.extend(in_slots.keys().cloned());
        let mut arr = Arr {
            pre: String::new(),
            n: 0,
        };
        for k in &keys {
            let st = s.state_by_id(&k.0).unwrap();
            let (kt, leaf) = keys_and_leaf(&state_type(st));
            let val = in_slots.get(k).cloned().unwrap_or(Value::Null);
            let mut args: Vec<String> =
                k.1.iter()
                    .zip(&kt)
                    .map(|(key, ty)| key_lit(key, ty))
                    .collect();
            args.push(lit(&val, &leaf, n, s));
            let _ = writeln!(f, "        h.pflowSet_{}({});", k.0, args.join(", "));
        }
        if let Some(w) = v.warp {
            let _ = writeln!(f, "        vm.warp({w});");
        }
        let caller = v.bindings.get("caller").cloned().unwrap_or(Value::Null);
        let mut args = vec![lit(&caller, "address", n, s)];
        for pv in p
            .net_params
            .iter()
            .chain(p.callbacks.iter().map(|c| &c.var))
        {
            let val = v.bindings.get(&pv.net).cloned().unwrap_or(Value::Null);
            args.push(arr.arg(&val, &pv.ty, n, s));
        }
        f.push_str(&arr.pre);
        let call = format!(
            "        h.pflowFire_{}({});\n",
            v.transition,
            args.join(", ")
        );
        match &v.contract {
            Outcome::Invalid { .. } => {
                let _ = writeln!(
                    f,
                    "        vm.expectRevert({});",
                    expected_revert(contract, p, v, s)
                );
                f.push_str(&call);
            }
            Outcome::Valid(out_m) => {
                let action = s.action_by_id(&v.transition).unwrap();
                if let Some(ev) = s.event_by_id(&action.event_id) {
                    let eb = action.event_bindings.clone().unwrap_or_default();
                    let mut bb = v.bindings.clone();
                    bb.entry("caller".into()).or_insert(caller.clone());
                    let mut earr = Arr {
                        pre: String::new(),
                        n: 100,
                    };
                    let mut eargs = Vec::new();
                    for prm in &ev.parameters {
                        let node = guard::parse(&eb[&prm.name]).unwrap();
                        let val = eval_expr(&node, s, &v.marking_in, &bb);
                        eargs.push(earr.arg(&val, &prm.typ, n, s));
                    }
                    f.push_str(&earr.pre);
                    let _ = writeln!(
                        f,
                        "        vm.expectEmit(true, true, true, true, address(h));"
                    );
                    let _ = writeln!(f, "        emit {}({});", ev.id, eargs.join(", "));
                }
                f.push_str(&call);
                let out_slots = slots(s, out_m);
                let mut all = keys.clone();
                all.extend(out_slots.keys().cloned());
                for k in &all {
                    let st = s.state_by_id(&k.0).unwrap();
                    let (kt, leaf) = keys_and_leaf(&state_type(st));
                    let want = out_slots.get(k).cloned().unwrap_or(Value::Null);
                    let kargs: Vec<String> =
                        k.1.iter()
                            .zip(&kt)
                            .map(|(key, ty)| key_lit(key, ty))
                            .collect();
                    let label = format!(
                        "{}{}",
                        k.0,
                        k.1.iter().map(|x| format!("[{x}]")).collect::<String>()
                    );
                    if let Some(sty) = s.struct_type(&leaf) {
                        let names: Vec<String> = sty
                            .fields
                            .iter()
                            .map(|fl| format!("{} {}", super::plan::sol_scalar(&fl.typ), fl.name))
                            .collect();
                        let _ = writeln!(
                            f,
                            "        {{\n            ({}) = h.{}({});",
                            names.join(", "),
                            k.0,
                            kargs.join(", ")
                        );
                        for fl in &sty.fields {
                            let fv = want.get(&fl.name).cloned().unwrap_or(Value::Null);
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
                        let _ = writeln!(
                            f,
                            "        require(h.{}({}) == {}, \"{label}\");",
                            k.0,
                            kargs.join(", "),
                            lit(&want, &leaf, n, s)
                        );
                    }
                }
                if let Some((claimed, at)) = &v.mismatch {
                    let claimed = firing::canonical(s, claimed);
                    assert_ne!(
                        claimed.get(at),
                        out_m.get(at),
                        "{}: the tampered place matches",
                        v.name
                    );
                    let _ = writeln!(f, "        // the vector's claimed output differs at {at}; the storage above is the net's");
                }
            }
        }
        f.push_str("    }\n");
    }
    super::traces::emit(&mut f, contract, doc, &net);
    f.push_str("}\n");
    (f, plans)
}

pub(super) fn key_lit(k: &str, ty: &str) -> String {
    match ty {
        "address" => addr_lit(k),
        "bytes32" => bytes32_lit(k),
        _ => k.to_string(),
    }
}

/// An event argument's value: the expression over the input marking and
/// the bindings.
pub(super) fn eval_expr(node: &Node, s: &pflow_tokenmodel::Schema, m: &Marking, b: &Bindings) -> Value {
    if let Node::Call { func, args } = node {
        if func == "address" && matches!(args.first(), Some(Node::Number(0))) {
            return Value::String(firing::value::ZERO_ADDRESS.into());
        }
    }
    let d = acl::desugar(node, s).unwrap_or_else(|_| node.clone());
    eval::eval_value(&d, s, m, b).unwrap_or(Value::Null)
}

pub const VM_INTERFACE: &str = "interface Vm {\n    function warp(uint256) external;\n    function prank(address) external;\n    function expectRevert(bytes calldata) external;\n    function expectEmit(bool, bool, bool, bool, address) external;\n    function recordLogs() external;\n    function getRecordedLogs() external returns (Log[] memory);\n    struct Log { bytes32[] topics; bytes data; address emitter; }\n}\n\n";

/// Counts by class, for reports: (agree, known disagreements, inapplicable).
pub fn tally(plans: &[VectorPlan]) -> (usize, usize, usize) {
    let mut t = (0, 0, 0);
    for p in plans {
        match p.class {
            Class::Agree => t.0 += 1,
            Class::KnownDisagreement(_) => t.1 += 1,
            Class::Inapplicable(_) => t.2 += 1,
        }
    }
    t
}

/// The binding sources a transition's vector depends on, for reports.
pub fn sources(p: &ActionPlan) -> Vec<BindingSource> {
    let mut v = Vec::new();
    if p.clock.is_some() {
        v.push(BindingSource::Clock);
    }
    if !p.views.is_empty() {
        v.push(BindingSource::View);
    }
    if !p.callbacks.is_empty() {
        v.push(BindingSource::Callback);
    }
    if p.signature.is_some() {
        v.push(BindingSource::Signature);
    }
    if p.verifier.is_some() {
        v.push(BindingSource::Verifier);
    }
    v
}
