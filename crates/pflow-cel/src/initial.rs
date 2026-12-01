//! The initial marking as a pure value: a point from the unit into each
//! place, tensored together.

use pflow_tokenmodel::firing::value::{canonical_value, check_integers, is_zero, state_type};
use pflow_tokenmodel::{Schema, State};
use serde_json::Value;

use crate::{canonical, Marking, Net};

/// The marking of no places: the monoidal unit every initial marking is
/// built out of.
pub fn unit() -> Marking {
    Marking::new()
}

/// The marking a single place starts in, a point `I -> P` from the unit
/// into that place's state space: its declared initial value (a token
/// count, or a data value) or, when it declares none, its type's zero
/// value. An opaque type with no initial value has no point to pick and
/// contributes nothing.
pub fn point(st: &State) -> Marking {
    point_in(&Schema::default(), st)
}

/// [`point`], with the schema's struct types known.
fn point_in(schema: &Schema, st: &State) -> Marking {
    let t = state_type(st);
    let mut v = if st.is_token() {
        Some(Value::from(st.initial_tokens()))
    } else {
        st.initial
            .as_ref()
            .filter(|v| check_integers(v).is_ok())
            .map(canonical_value)
    };
    if v.as_ref().is_none_or(|v| !t.is_map() && is_zero(v)) {
        v = t.zero_value(schema);
    }
    let mut m = unit();
    if let Some(v) = v {
        m.insert(st.id.clone(), v);
    }
    m
}

/// Two disjoint sets of places side by side (the monoidal product). Refuses
/// markings that share a place: a place has one initial value.
pub fn tensor(a: Marking, b: Marking) -> Result<Marking, String> {
    let mut out = a;
    for (k, v) in b {
        if out.contains_key(&k) {
            return Err(format!("place {k:?} is in both markings"));
        }
        out.insert(k, v);
    }
    Ok(out)
}

/// The net's initial marking, a pure value: the tensor of every place's
/// [`point`], in declaration order. Genesis is not a special case: it is
/// this value, and the first transaction is validated against it like any
/// other.
pub fn initial_marking(net: &Net) -> Result<Marking, String> {
    let mut m = unit();
    for st in &net.schema.states {
        m = tensor(m, point_in(&net.schema, st))?;
    }
    Ok(canonical(net, &m))
}
