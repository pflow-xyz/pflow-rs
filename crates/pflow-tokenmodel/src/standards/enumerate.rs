//! The transactions a bounded domain offers an action at a marking.
//!
//! [`walk`](super::walk) draws one transaction at random; this enumerates
//! them: every combination of the action's free variables over a
//! [`Domain`] (subsampled, by a fixed seed, past `cap` combinations), each
//! then built the way a wallet would, with the bindings the guard defines
//! by equality pinned, as the walk does. The result is the same for the
//! same inputs: no clock, no global rng.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Value};

use super::reference;
use super::walk::{free_vars, ints_in, pin, scalar_ty, Rng, Ty, ADMIN, B, C, MINTER, ZERO};
use crate::acl;
use crate::firing::{Bindings, Marking};
use crate::schema::{BindingSource, Schema};

/// The values a bounded exploration draws bindings from.
#[derive(Debug, Clone)]
pub struct Domain {
    pub name: &'static str,
    /// Who sends a transaction.
    pub callers: Vec<String>,
    /// The address-typed bindings (`to`, `from`, `spender`, ...).
    pub accounts: Vec<String>,
    /// Integer bindings, before the ones the marking suggests.
    pub ints: Vec<i64>,
    /// A number the marking holds (or one more, or one less) joins the
    /// integer domain when it is at most this, or within three of
    /// `i64::MAX`: the edges of the type, and the first few values.
    pub small_limit: i64,
    /// Values for a clock binding.
    pub clocks: Vec<i64>,
}

impl Domain {
    /// Small numbers and a few accounts: where reachability is exhaustive
    /// when the net allows it.
    pub fn small() -> Domain {
        Domain {
            name: "small",
            callers: vec![ADMIN.into(), MINTER.into(), B.into(), C.into()],
            accounts: vec![ADMIN.into(), MINTER.into(), B.into(), C.into(), ZERO.into()],
            ints: vec![0, 1, 2, 3],
            small_limit: 6,
            clocks: vec![1, 50, 1000],
        }
    }

    /// The edges of `int64` (the suite's integer, docs/standards.md
    /// "Integers"): zero, one, two, `i64::MAX - 1` and `i64::MAX`, the zero
    /// address as a caller and as every address binding, self-transfers
    /// (an account is also its own counterparty).
    pub fn edge() -> Domain {
        Domain {
            name: "edge",
            callers: vec![ADMIN.into(), MINTER.into(), B.into(), ZERO.into()],
            accounts: vec![ADMIN.into(), MINTER.into(), B.into(), ZERO.into()],
            ints: vec![0, 1, 2, i64::MAX - 1, i64::MAX],
            small_limit: 2,
            clocks: vec![0, 1, 1000],
        }
    }

    fn keeps(&self, x: i64) -> bool {
        x >= 0 && (x <= self.small_limit || x >= i64::MAX - 3)
    }

    fn ints_at(&self, m: &Marking) -> Vec<i64> {
        let mut seen: BTreeSet<i64> = self.ints.iter().copied().collect();
        let mut here = BTreeSet::new();
        for v in m.values() {
            ints_in(v, &mut here);
        }
        for x in here {
            for y in [x.checked_sub(1), Some(x), x.checked_add(1)].into_iter().flatten() {
                if self.keeps(y) {
                    seen.insert(y);
                }
            }
        }
        seen.into_iter().collect()
    }
}

fn fnv(s: &str) -> u64 {
    s.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3))
}

fn value_for(sch: &Schema, ty: &Ty, dom: &Domain, ints: &[i64]) -> Vec<Value> {
    match ty {
        Ty::Address => dom.accounts.iter().map(|a| json!(a)).collect(),
        Ty::Int => ints.iter().map(|i| json!(i)).collect(),
        Ty::Bool => vec![json!(true), json!(false)],
        Ty::Bytes32 => {
            let mut ids: Vec<String> = sch.roles.iter().map(|r| r.id.clone()).collect();
            ids.push(format!("0x{}", "11".repeat(32)));
            ids.into_iter().map(|s| json!(s)).collect()
        }
        // The batch's length is its own dimension, see `enumerate`.
        Ty::Array => vec![Value::Null],
        Ty::Struct(name) => {
            let st = sch.struct_type(name).unwrap();
            (0..2usize)
                .map(|k| {
                    let mut m = serde_json::Map::new();
                    for f in &st.fields {
                        let v = match scalar_ty(sch, &f.typ) {
                            Ty::Address => json!(dom.accounts[k % dom.accounts.len()]),
                            Ty::Bool => json!(k == 0),
                            Ty::Bytes32 => json!(format!("0x{}", "11".repeat(32))),
                            _ => json!(ints[(k * 2) % ints.len()]),
                        };
                        m.insert(f.name.clone(), v);
                    }
                    Value::Object(m)
                })
                .collect()
        }
    }
}

/// The transactions `action` is offered at `m` over `dom`: at most about
/// `cap` raw combinations of the free variables, each in up to
/// [`VARIANTS`] built forms, deduplicated, in a fixed order.
pub fn enumerate(sch: &Schema, m: &Marking, action: &str, dom: &Domain, cap: usize) -> Vec<Bindings> {
    let a = sch.action_by_id(action).unwrap();
    let ints = dom.ints_at(m);
    let free = free_vars(sch, action);

    // One dimension per variable: its name, its values.
    // A net of tokens only has no caller to speak of.
    let mut dims: Vec<(String, Vec<Value>)> = Vec::new();
    if sch.states.iter().any(|s| !s.is_token()) {
        dims.push(("caller".into(), dom.callers.iter().map(|c| json!(c)).collect()));
    }
    let arrays: Vec<&String> = free.iter().filter(|(_, t)| **t == Ty::Array).map(|(n, _)| n).collect();
    for (name, ty) in &free {
        dims.push((name.clone(), value_for(sch, ty, dom, &ints)));
    }
    for d in &a.bindings {
        let vals = match (d.source, d.typ.as_str()) {
            (_, "bool") => vec![json!(true), json!(false)],
            (_, "address") => dom.accounts.iter().map(|a| json!(a)).collect(),
            (BindingSource::Clock, _) => dom.clocks.iter().map(|c| json!(c)).collect(),
            // Views are computed below, from the marking.
            (BindingSource::View, _) => vec![json!(0)],
            _ => ints.iter().map(|i| json!(i)).collect(),
        };
        dims.push((d.name.clone(), vals));
    }
    // A batch's length (0, 1 or 2) is one dimension shared by its arrays.
    if !arrays.is_empty() {
        dims.push(("#batch".into(), vec![json!(0), json!(1), json!(2)]));
    }

    let total: u128 = dims.iter().map(|(_, v)| v.len() as u128).product();
    let indices: Vec<Vec<usize>> = if total <= cap as u128 {
        let mut all = vec![Vec::new()];
        for (_, vals) in &dims {
            all = all
                .into_iter()
                .flat_map(|p| {
                    (0..vals.len()).map(move |i| {
                        let mut q = p.clone();
                        q.push(i);
                        q
                    })
                })
                .collect();
        }
        all
    } else {
        let mut rng = Rng(fnv(&format!("{action}{m:?}{}", dom.name)).wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let mut seen = BTreeSet::new();
        let mut out = Vec::new();
        for _ in 0..cap * 3 {
            if out.len() == cap {
                break;
            }
            let idx: Vec<usize> = dims.iter().map(|(_, v)| rng.below(v.len())).collect();
            if seen.insert(idx.clone()) {
                out.push(idx);
            }
        }
        out
    };

    let mut result: BTreeSet<String> = BTreeSet::new();
    let mut out: Vec<Bindings> = Vec::new();
    for idx in indices {
        let mut b = Bindings::new();
        let mut batch = 0usize;
        for ((name, vals), i) in dims.iter().zip(&idx) {
            if name == "#batch" {
                batch = vals[*i].as_u64().unwrap_or(0) as usize;
            } else {
                b.insert(name.clone(), vals[*i].clone());
            }
        }
        for (vi, name) in arrays.iter().enumerate() {
            let xs: Vec<Value> = (0..batch).map(|j| json!(ints[(vi * 2 + j) % ints.len()])).collect();
            b.insert((*name).clone(), Value::Array(xs));
        }
        let at = b
            .iter()
            .find(|(n, _)| a.bindings.iter().any(|d| d.source == BindingSource::Clock && &d.name == *n))
            .and_then(|(_, v)| v.as_i64())
            .unwrap_or(dom.clocks[0]);
        for form in forms(sch, a, m, &b, &free, at) {
            if result.insert(serde_json::to_string(&form).unwrap()) {
                out.push(form);
            }
        }
    }
    out
}

/// How many built forms one combination yields, at most.
pub const VARIANTS: usize = 5;

fn forms(
    sch: &Schema,
    a: &crate::schema::Action,
    m: &Marking,
    b: &Bindings,
    free: &BTreeMap<String, Ty>,
    at: i64,
) -> Vec<Bindings> {
    let views = |b: &mut Bindings| {
        for d in a.bindings.iter().filter(|d| d.source == BindingSource::View) {
            if let Some(v) = reference::view_binding(sch, &a.id, &d.name, m, b, at) {
                b.insert(d.name.clone(), json!(v));
            }
        }
    };
    let mut raw = b.clone();
    views(&mut raw);
    let mut out = vec![raw.clone()];
    let Ok(Some(g)) = acl::effective_guard(sch, a) else { return out };
    for (with_caller, reverse, boundary) in [
        (false, false, false),
        (true, false, true),
        (false, true, true),
        (true, true, false),
    ] {
        let mut pinnable = free.clone();
        if with_caller {
            pinnable.insert("caller".into(), Ty::Address);
        }
        for d in &a.bindings {
            if d.typ != "bool" && d.source != BindingSource::View {
                pinnable.insert(d.name.clone(), Ty::Int);
            }
        }
        let mut x = raw.clone();
        for _ in 0..2 {
            let mut pinned = BTreeSet::new();
            if reverse {
                pin(sch, &g, m, &mut x, &pinnable, true, true, boundary, &mut pinned);
                pin(sch, &g, m, &mut x, &pinnable, false, true, boundary, &mut pinned);
            } else {
                pin(sch, &g, m, &mut x, &pinnable, false, false, boundary, &mut pinned);
                pin(sch, &g, m, &mut x, &pinnable, false, false, boundary, &mut pinned);
            }
            views(&mut x);
        }
        out.push(x);
    }
    out
}
