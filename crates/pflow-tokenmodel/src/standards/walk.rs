//! Seeded random walks over a standard, and the client they use: what
//! builds a transaction for an action from the current marking, the way a
//! wallet would. Used by the standards tests (constraints hold, every
//! action fires) and by pflow-cel's conformance generator, which records
//! the firings a walk makes as vectors.
//!
//! The client draws the action's free variables (inferred from the arcs and
//! guard) from small domains, then pins every binding the guard defines by
//! equality (`current == allowances[caller][spender]`, `shares == ...`,
//! `s.total == total`), in a disjunction the first branch that holds.
//! Half the time it also pins `caller` (the token's owner, a role holder).

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Value};

use super::{reference, Standard};
use crate::acl;
use crate::firing::{self, eval, value, Bindings, Marking};
use crate::guard::Node;
use crate::schema::{BindingSource, Schema};
use crate::Runtime;

/// The genesis `defaultAdmin` and `initialOwner`.
pub const ADMIN: &str = "0x00000000000000000000000000000000000000a1";
/// The genesis `minter`.
pub const MINTER: &str = "0x00000000000000000000000000000000000000a2";
/// Two other accounts.
pub const B: &str = "0x00000000000000000000000000000000000000b0";
pub const C: &str = "0x00000000000000000000000000000000000000c3";
/// An account a walk never uses: no role, no tokens, not the owner.
pub const STRANGER: &str = "0x000000000000000000000000000000000000dead";
pub const ZERO: &str = value::ZERO_ADDRESS;

/// The deployment arguments walks use: the accounts, and the metadata the
/// declared views return.
pub fn genesis_args() -> BTreeMap<String, Value> {
    let mut m: BTreeMap<String, Value> = [
        ("initialOwner", ADMIN),
        ("defaultAdmin", ADMIN),
        ("minter", MINTER),
        ("name", "Pflow Token"),
        ("symbol", "PFLOW"),
        ("baseURI", "https://pflow.xyz/token/"),
        ("uri", "https://pflow.xyz/token/{id}.json"),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), json!(v)))
    .collect();
    m.insert("decimals".into(), json!(18));
    m
}

/// A Runtime at the standard's genesis, deployed with [`genesis_args`].
pub fn deploy(s: &Standard) -> Runtime {
    Runtime::new(s.schema.instantiate(&genesis_args()).expect("instantiate"))
}

/// One step of a walk: the marking before, the action and bindings, and
/// what firing them came to.
pub struct Step<'a> {
    pub before: &'a Marking,
    pub after: &'a Marking,
    pub action: &'a str,
    pub bindings: &'a Bindings,
    pub result: &'a Result<(), firing::Violation>,
}

/// Walks the standard from genesis for `steps` steps with seed `seed`,
/// calling `f` after every step.
pub fn walk(s: &Standard, seed: u64, steps: usize, f: &mut dyn FnMut(&Runtime, Step<'_>)) {
    let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    let mut rt = deploy(s);
    let actions: Vec<String> = rt.schema.actions.iter().map(|a| a.id.clone()).collect();
    for _ in 0..steps {
        let mut t = rng.pick(&actions).clone();
        // Giving up ownership or a role ends most of a walk early: try it
        // a tenth as often as the rest.
        if t.starts_with("renounce") && !rng.chance(10) {
            t = rng.pick(&actions).clone();
        }
        let b = propose_bindings(&mut rng, &rt, &t);
        let before = rt.marking_json();
        let r = rt.fire(&t, &b);
        let after = rt.marking_json();
        f(
            &rt,
            Step {
                before: &before,
                after: &after,
                action: &t,
                bindings: &b,
                result: &r,
            },
        );
    }
}


/// xorshift64.
pub struct Rng(pub u64);

impl Rng {
    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    pub fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    pub fn pick<'a, T>(&mut self, xs: &'a [T]) -> &'a T {
        &xs[self.below(xs.len())]
    }
    pub fn chance(&mut self, pct: u64) -> bool {
        self.next() % 100 < pct
    }
}

/// What a free variable of an action is, inferred from the arcs that use
/// it (a map key or a leaf of a place) and, failing that, its name.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Ty {
    Address,
    Int,
    Bool,
    Bytes32,
    Struct(String),
    Array,
}

pub(super) fn scalar_ty(sch: &Schema, name: &str) -> Ty {
    match value::class_of(sch, name) {
        value::LeafClass::Address => Ty::Address,
        value::LeafClass::Bool => Ty::Bool,
        value::LeafClass::Bytes32 => Ty::Bytes32,
        value::LeafClass::Struct => Ty::Struct(name.to_string()),
        _ => Ty::Int,
    }
}

pub(super) fn free_vars(sch: &Schema, action: &str) -> BTreeMap<String, Ty> {
    let a = sch.action_by_id(action).unwrap();
    let mut out: BTreeMap<String, Ty> = BTreeMap::new();
    for arc in sch
        .arcs
        .iter()
        .filter(|x| x.source == action || x.target == action)
    {
        let place = sch
            .state_by_id(&arc.source)
            .or_else(|| sch.state_by_id(&arc.target))
            .unwrap();
        let mut t = value::state_type(place);
        for k in &arc.keys {
            let value::ValueType::Map { key, elem } = t.clone() else {
                break;
            };
            if k != "caller" {
                let ty = if arc.batch && k.ends_with('s') {
                    Ty::Array
                } else {
                    scalar_ty(sch, &key)
                };
                out.entry(k.clone()).or_insert(ty);
            }
            t = *elem;
        }
        let v = firing::arc_value_name(sch, arc, &Bindings::new());
        // An input arc on a non-numeric place clears it: its value is unused.
        let clears = arc.target == action && !value::class_of(sch, t.leaf()).is_numeric();
        if firing::arc_literal(v).is_none() && v != "caller" && !place.is_token() && !clears {
            let ty = if arc.batch {
                Ty::Array
            } else {
                scalar_ty(sch, t.leaf())
            };
            out.entry(v.to_string()).or_insert(ty);
        }
    }
    if let Ok(Some(g)) = acl::effective_guard(sch, a) {
        for i in identifiers(&g) {
            if sch.state_by_id(&i).is_some()
                || i == "caller"
                || a.bindings.iter().any(|b| b.name == i)
            {
                continue;
            }
            let ty = match i.as_str() {
                "role" => Ty::Bytes32,
                n if [
                    "to",
                    "from",
                    "owner",
                    "spender",
                    "account",
                    "operator",
                    "receiver",
                    "beneficiary",
                    "user",
                    "newOwner",
                    "shareOwner",
                    "moved",
                    "callerConfirmation",
                ]
                .contains(&n) =>
                {
                    Ty::Address
                }
                _ => Ty::Int,
            };
            out.entry(i).or_insert(ty);
        }
    }
    out
}

pub(super) fn ints_in(v: &Value, out: &mut BTreeSet<i64>) {
    match v {
        Value::Number(n) => {
            out.insert(n.as_i64().unwrap_or(0));
        }
        Value::Object(m) => {
            for (k, e) in m {
                if let Ok(i) = k.parse::<i64>() {
                    out.insert(i);
                }
                ints_in(e, out);
            }
        }
        _ => {}
    }
}

fn random_value(rng: &mut Rng, sch: &Schema, ty: &Ty, ints: &[i64]) -> Value {
    let addrs = [ADMIN, MINTER, B, C, ZERO];
    match ty {
        Ty::Address => json!(rng.pick(&addrs)),
        Ty::Int => json!(rng.pick(ints)),
        Ty::Bool => json!(rng.chance(60)),
        Ty::Bytes32 => {
            let mut ids: Vec<String> = sch.roles.iter().map(|r| r.id.clone()).collect();
            ids.push(format!("0x{}", "11".repeat(32)));
            json!(rng.pick(&ids))
        }
        Ty::Array => {
            let n = rng.below(3);
            json!((0..n).map(|_| *rng.pick(ints)).collect::<Vec<_>>())
        }
        Ty::Struct(name) => {
            let st = sch.struct_type(name).unwrap();
            let mut m = serde_json::Map::new();
            for f in &st.fields {
                m.insert(
                    f.name.clone(),
                    random_value(rng, sch, &scalar_ty(sch, &f.typ), ints),
                );
            }
            Value::Object(m)
        }
    }
}

/// Pins the bindings the guard defines by equality (`current ==
/// allowances[caller][spender]`, `shares == …`, `s.total == total`, and
/// `expr == x` as well as `x == expr`), as a client builds a transaction;
/// in a disjunction, the first branch that then holds. With `track`, a
/// binding pinned once stays pinned, so a chain (`from == caller &&
/// owners[t] == from`, read backwards) pins `from` from the owner and then
/// `caller` from `from`.
#[allow(clippy::too_many_arguments)]
pub(super) fn pin(
    sch: &Schema,
    g: &Node,
    m: &Marking,
    b: &mut Bindings,
    free: &BTreeMap<String, Ty>,
    rev: bool,
    track: bool,
    boundary: bool,
    pinned: &mut BTreeSet<String>,
) {
    let mut cs = g.conjuncts();
    if rev {
        cs.reverse();
    }
    for c in cs {
        match c {
            Node::Binary { op, left, right } if op == "==" => {
                let can = |x: &str, pinned: &BTreeSet<String>| {
                    free.contains_key(x) && !(track && pinned.contains(x))
                };
                let target = |n: &Node| -> Option<(String, Option<String>)> {
                    match n {
                        Node::Identifier(x) => Some((x.clone(), None)),
                        Node::Field { object, field } => match object.as_ref() {
                            Node::Identifier(x) => Some((x.clone(), Some(field.clone()))),
                            _ => None,
                        },
                        _ => None,
                    }
                };
                for (lhs, rhs) in [(left, right), (right, left)] {
                    let Some((x, field)) = target(lhs) else { continue };
                    if !can(&x, pinned) {
                        continue;
                    }
                    let Ok(v) = eval::eval_value(rhs, sch, m, b) else { continue };
                    match field {
                        None => {
                            b.insert(x.clone(), v);
                        }
                        Some(f) => match b.get_mut(&x) {
                            Some(Value::Object(o)) => {
                                o.insert(f, v);
                            }
                            _ => continue,
                        },
                    }
                    pinned.insert(x);
                    break;
                }
            }
            // At the boundary: `x <= e` (or `e >= x`) pins x := e.
            Node::Binary { op, left, right } if boundary && (op == "<=" || op == ">=") => {
                let (x, e) = if op == "<=" { (left, right) } else { (right, left) };
                if let Node::Identifier(x) = x.as_ref() {
                    if free.contains_key(x) && !(track && pinned.contains(x)) {
                        if let Ok(v) = eval::eval_value(e, sch, m, b) {
                            b.insert(x.clone(), v);
                            pinned.insert(x.clone());
                        }
                    }
                }
            }
            // A bare boolean conjunct over a free binding: make it hold.
            Node::Unary { op, operand } if op == "!" => set_bool(operand, false, b, free),
            Node::Field { .. } | Node::Identifier(_) => set_bool(c, true, b, free),
            Node::Binary { op, left, right } if op == "||" => {
                for branch in [left, right] {
                    let mut trial = b.clone();
                    let mut tp = pinned.clone();
                    pin(sch, branch, m, &mut trial, free, false, track, boundary, &mut tp);
                    if eval::eval_guard(branch, sch, m, &trial) == Ok(true) {
                        *b = trial;
                        *pinned = tp;
                        break;
                    }
                }
            }
            _ => {}
        }
    }
}

/// A transaction for `action` from the Runtime's current marking.
pub fn propose_bindings(rng: &mut Rng, rt: &Runtime, action: &str) -> Bindings {
    let sch = &rt.schema;
    let a = sch.action_by_id(action).unwrap();
    let m = rt.marking_json();
    let mut ints: BTreeSet<i64> = [0, 1, 2, 3, 5, 10, 100].into_iter().collect();
    for v in m.values() {
        ints_in(v, &mut ints);
    }
    let ints: Vec<i64> = ints
        .into_iter()
        .filter(|i| (0..=1_000_000).contains(i))
        .collect();
    let free = free_vars(sch, action);
    let mut b = Bindings::new();
    b.insert("caller".into(), json!(rng.pick(&[ADMIN, MINTER, B, C])));
    for (name, ty) in &free {
        b.insert(name.clone(), random_value(rng, sch, ty, &ints));
    }
    for d in &a.bindings {
        let v = match (d.source, d.typ.as_str()) {
            (_, "bool") => json!(rng.chance(85)),
            (_, "address") => random_value(rng, sch, &Ty::Address, &ints),
            (BindingSource::Clock, _) => json!(rng.pick(&[1, 5, 50, 1000])),
            _ => json!(rng.pick(&ints)),
        };
        b.insert(d.name.clone(), v);
    }
    // A view binding is what the contract computes from the marking
    // (`reference`), at a block time drawn here when the action has no
    // clock binding of its own.
    let at = *rng.pick(&ints);
    let views = |b: &mut Bindings| {
        for d in a.bindings.iter().filter(|d| d.source == BindingSource::View) {
            if let Some(v) = reference::view_binding(sch, action, &d.name, &m, b, at) {
                b.insert(d.name.clone(), json!(v));
            }
        }
    };
    views(&mut b);
    if let Ok(Some(g)) = acl::effective_guard(sch, a) {
        // A free integer that indexes a place (`schedules[tokenId]`) is
        // mostly one of the keys the place holds.
        for (name, ty) in &free {
            if *ty != Ty::Int || !rng.chance(70) {
                continue;
            }
            let mut keys: Vec<i64> = Vec::new();
            g.walk(&mut |n| {
                if let Node::Index { object, index } = n {
                    if let (Node::Identifier(p), Node::Identifier(x)) = (object.as_ref(), index.as_ref()) {
                        if x == name && sch.state_by_id(p).is_some() {
                            if let Some(Value::Object(o)) = m.get(p) {
                                keys.extend(o.keys().filter_map(|k| k.parse::<i64>().ok()));
                            }
                        }
                    }
                }
            });
            if !keys.is_empty() {
                b.insert(name.clone(), json!(*rng.pick(&keys)));
            }
        }
        // Half the time the transaction comes from whoever the guard asks
        // for (the owner of the token, the role holder): caller is pinned
        // like any other binding.
        let mut pinnable = free.clone();
        if rng.chance(50) {
            pinnable.insert("caller".into(), Ty::Address);
        }
        // Declared bindings are the client's to supply too, except a
        // view's value, which the contract computes.
        for d in &a.bindings {
            if d.typ != "bool" && d.source != BindingSource::View {
                pinnable.insert(d.name.clone(), Ty::Int);
            }
        }
        let boundary = rng.chance(50);
        let mut pinned = BTreeSet::new();
        let fwd = rng.chance(50);
        for _ in 0..2 {
            let mut pinned = pinned.clone();
            if fwd {
                pin(sch, &g, &m, &mut b, &pinnable, false, false, boundary, &mut pinned);
                pin(sch, &g, &m, &mut b, &pinnable, false, false, boundary, &mut pinned);
            } else {
                pin(sch, &g, &m, &mut b, &pinnable, true, true, boundary, &mut pinned);
                pin(sch, &g, &m, &mut b, &pinnable, false, true, boundary, &mut pinned);
            }
            // The views read what the pins chose (the owner, the token,
            // the clock): computed again, and the pins redone over them.
            views(&mut b);
        }
        let _ = &mut pinned;
    }
    b
}


fn identifiers(n: &Node) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    n.walk(&mut |x| {
        if let Node::Identifier(i) = x {
            out.insert(i.clone());
        }
    });
    out
}

/// The number of steps the standards tests walk: longer for schemas with
/// more actions.
pub fn steps_for(s: &Standard) -> usize {
    (25 * s.schema.actions.len()).max(250)
}

fn set_bool(n: &Node, v: bool, b: &mut Bindings, free: &BTreeMap<String, Ty>) {
    match n {
        Node::Identifier(x) if matches!(free.get(x), Some(Ty::Bool)) => {
            b.insert(x.clone(), json!(v));
        }
        Node::Field { object, field } => {
            if let Node::Identifier(x) = object.as_ref() {
                if free.contains_key(x) {
                    if let Some(Value::Object(o)) = b.get_mut(x) {
                        o.insert(field.clone(), json!(v));
                    }
                }
            }
        }
        _ => {}
    }
}
