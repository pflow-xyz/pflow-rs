//! `validate_firing`: (a) enablement, (b) the guard, (c) the effect.

use std::collections::BTreeMap;

use pflow_tokenmodel::{Arc, ArcType, State};
use serde_json::{Map, Value};

use crate::eval::check_guard;
use crate::marking::{
    canonical, check_integers, check_marking, check_value, state_type, Bindings, Marking, Net,
};
use crate::types::{class_of, int_keyed, parse_int_key, LeafClass, ValueType};
use crate::{Kind, Violation};

/// Decides whether firing `transition` with `bindings` takes `marking_in` to
/// `marking_out`: `Ok(())` when the firing is valid, otherwise the first
/// [`Violation`], checking in this order: the proposal is well formed; (a)
/// the transition is enabled; (b) its guard holds; (c) `marking_out` is
/// `marking_in` plus the transition's effect.
///
/// It computes the expected output only to compare it: the proposal carries
/// the output, and the validator asserts.
pub fn validate_firing(
    net: &Net,
    marking_in: &Marking,
    transition: &str,
    bindings: &Bindings,
    marking_out: &Marking,
) -> Result<(), Violation> {
    let expected = propose_firing(net, marking_in, transition, bindings)?;
    check_marking(net, marking_out, "out")?;
    let got = canonical(net, marking_out);
    for st in &net.schema.states {
        let (want, have) = (expected.get(&st.id), got.get(&st.id));
        if want != have {
            return Err(Violation::new(
                Kind::MarkingMismatch,
                &st.id,
                format!("want {}, proposed {}", show(want), show(have)),
            ));
        }
    }
    Ok(())
}

/// The output marking a valid firing must propose, in canonical form, or the
/// [`Violation`] that makes any proposal invalid: what a client builds a
/// transaction with, never what a validator trusts.
pub fn propose_firing(
    net: &Net,
    marking_in: &Marking,
    transition: &str,
    bindings: &Bindings,
) -> Result<Marking, Violation> {
    let s = &net.schema;
    if s.action_by_id(transition).is_none() {
        return Err(Violation::new(Kind::UnknownTransition, transition, ""));
    }
    check_marking(net, marking_in, "in")?;
    for (name, v) in bindings {
        check_integers(v).map_err(|e| Violation::new(Kind::MalformedBindings, name, e))?;
    }
    for name in bindings.keys() {
        if s.state_by_id(name).is_some() {
            return Err(Violation::new(Kind::BindingShadowsState, name, ""));
        }
    }
    let mk = canonical(net, marking_in);
    let tokens = |id: &str| mk.get(id).and_then(Value::as_i64).unwrap_or(0);

    // (a) Enablement: every token arc in, in arc order, then capacities.
    let mut delta: BTreeMap<&str, i64> = BTreeMap::new();
    for arc in &s.arcs {
        if arc.target == transition {
            if let Some(st) = s.state_by_id(&arc.source).filter(|st| st.is_token()) {
                let (have, w) = (tokens(&st.id), arc.effective_weight());
                if arc.typ == ArcType::Inhibitor {
                    if have >= w {
                        return Err(Violation::new(
                            Kind::Inhibited,
                            &st.id,
                            format!("holds {have}, inhibitor weight {w}"),
                        ));
                    }
                } else if have < w {
                    return Err(Violation::new(
                        Kind::InsufficientTokens,
                        &st.id,
                        format!("holds {have}, needs {w}"),
                    ));
                }
                if !arc.is_read_only() {
                    *delta.entry(&st.id).or_default() -= w;
                }
            }
        }
        if arc.source == transition {
            if let Some(st) = s.state_by_id(&arc.target).filter(|st| st.is_token()) {
                *delta.entry(&st.id).or_default() += arc.effective_weight();
            }
        }
    }
    for st in s.states.iter().filter(|st| st.is_token()) {
        let after = tokens(&st.id) + delta.get(st.id.as_str()).copied().unwrap_or(0);
        let cap = net.capacity.get(&st.id).copied().unwrap_or(0);
        if cap > 0 && after > cap {
            return Err(Violation::new(
                Kind::CapacityExceeded,
                &st.id,
                format!("would hold {after}, capacity {cap}"),
            ));
        }
    }

    // (b) The guard, in CEL, over the input marking and the bindings.
    check_guard(net, &mk, transition, bindings)?;

    // (c) The effect: inputs, then outputs, in arc order, as a contract
    // applies them.
    let mut next = mk.clone();
    for st in s.states.iter().filter(|st| st.is_token()) {
        let after = tokens(&st.id) + delta.get(st.id.as_str()).copied().unwrap_or(0);
        next.insert(st.id.clone(), Value::from(after));
    }
    for output in [false, true] {
        for arc in &s.arcs {
            let id = match output {
                false if arc.target == transition => &arc.source,
                true if arc.source == transition => &arc.target,
                _ => continue,
            };
            if let Some(st) = s.state_by_id(id).filter(|st| !st.is_token()) {
                apply_data_arc(&mut next, st, arc, bindings, output)?;
            }
        }
    }
    Ok(canonical(net, &next))
}

/// Moves an arc's value into (output) or out of (input) a data place: added
/// or subtracted for a numeric value type, assigned (output) or cleared
/// (input) for the others.
fn apply_data_arc(
    m: &mut Marking,
    st: &State,
    arc: &Arc,
    binds: &Bindings,
    output: bool,
) -> Result<(), Violation> {
    let t = state_type(st);
    if arc.keys.len() != t.depth() {
        return Err(Violation::new(
            Kind::UnsupportedArc,
            &st.id,
            format!("{} keys for {t} ({} map levels)", arc.keys.len(), t.depth()),
        ));
    }
    // The path of map keys, as the marking spells them.
    let mut path = Vec::with_capacity(arc.keys.len());
    let mut lvl = &t;
    for name in &arc.keys {
        let ValueType::Map { key, elem } = lvl else {
            unreachable!("depth checked")
        };
        let bv = binds.get(name).ok_or_else(|| {
            Violation::new(
                Kind::MissingBinding,
                name,
                format!("an arc key of {}", st.id),
            )
        })?;
        let k = match bv {
            Value::Number(n) => {
                if !int_keyed(key) {
                    return Err(Violation::new(
                        Kind::MalformedBindings,
                        name,
                        format!("an integer key for a {key} key"),
                    ));
                }
                n.as_i64().expect("integers checked").to_string()
            }
            Value::String(k) => {
                if int_keyed(key) && parse_int_key(k).is_none() {
                    return Err(Violation::new(
                        Kind::MalformedBindings,
                        name,
                        "not an integer key",
                    ));
                }
                k.clone()
            }
            _ => {
                return Err(Violation::new(
                    Kind::MalformedBindings,
                    name,
                    "a map key must be an integer or a string",
                ))
            }
        };
        path.push(k);
        lvl = elem;
    }
    let leaf = ValueType::Scalar(t.leaf().to_string());
    let class = class_of(t.leaf());

    // The value the arc carries: a literal integer, or a binding.
    let vname = if arc.value.is_empty() {
        "amount"
    } else {
        arc.value.as_str()
    };
    let value: Option<Value> = match vname.parse::<i64>() {
        Ok(n) => Some(Value::from(n)),
        Err(_) => binds.get(vname).cloned(),
    };
    let numeric = matches!(class, LeafClass::Unsigned | LeafClass::Signed);
    if value.is_none() && (numeric || output) {
        return Err(Violation::new(
            Kind::MissingBinding,
            vname,
            format!("the value of an arc on {}", st.id),
        ));
    }

    // The slot the leaf lives in, creating maps on the way.
    let slot: &mut Value = if path.is_empty() {
        m.entry(st.id.clone()).or_insert(Value::Null)
    } else {
        let mut cur = m
            .entry(st.id.clone())
            .or_insert_with(|| Value::Object(Map::new()));
        for k in &path {
            if !cur.is_object() {
                *cur = Value::Object(Map::new());
            }
            cur = cur
                .as_object_mut()
                .expect("object")
                .entry(k.clone())
                .or_insert(Value::Null);
        }
        cur
    };
    if numeric {
        let n = value.as_ref().and_then(Value::as_i64).ok_or_else(|| {
            Violation::new(
                Kind::MalformedBindings,
                vname,
                "an amount must be an integer",
            )
        })?;
        if class == LeafClass::Unsigned && n < 0 {
            return Err(Violation::new(
                Kind::MalformedBindings,
                vname,
                "a negative amount for an unsigned place",
            ));
        }
        let cur = slot.as_i64().unwrap_or(0);
        let r = if output {
            cur.checked_add(n)
        } else {
            cur.checked_sub(n)
        }
        .ok_or_else(|| Violation::new(Kind::Overflow, &st.id, ""))?;
        if class == LeafClass::Unsigned && r < 0 {
            return Err(Violation::new(
                Kind::Underflow,
                &st.id,
                format!("{cur} - {n}"),
            ));
        }
        *slot = Value::from(r);
    } else if !output {
        *slot = leaf.zero_value().unwrap_or(Value::Null);
    } else {
        let v = value.expect("checked above");
        check_value(&leaf, &v).map_err(|e| Violation::new(Kind::MalformedBindings, vname, e))?;
        *slot = v;
    }
    Ok(())
}

fn show(v: Option<&Value>) -> String {
    match v {
        None => "nothing".into(),
        Some(v) => v.to_string(),
    }
}
