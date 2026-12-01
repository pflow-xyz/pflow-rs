//! Nets, markings and bindings: their shapes, checks and canonical form.

use std::collections::BTreeMap;

use pflow_tokenmodel::{Schema, State};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::types::{class_of, int_keyed, parse_int_key, LeafClass, ValueType, ZERO_ADDRESS};
use crate::{Kind, Violation};

/// What a firing is validated against: a token-model schema (states,
/// actions, arcs, guards; the JSON go-pflow's tokenmodel marshals) and the
/// capacities of its token places, which the schema has no field for.
///
/// A capacity of zero, or a place absent from `capacity`, is unbounded, as
/// in the metamodel firing rule.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Net {
    pub schema: Schema,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub capacity: BTreeMap<String, i64>,
}

impl Net {
    pub fn new(schema: Schema) -> Self {
        Net {
            schema,
            capacity: BTreeMap::new(),
        }
    }
}

/// Each place's value: a token count (a non-negative integer) for a token
/// place; for a data place a value of its declared type or, for a map type,
/// a JSON object keyed by strings (decimal strings for integer keys). An
/// absent place or entry holds its type's zero value, so markings that
/// differ only in explicit zeros are equal.
pub type Marking = BTreeMap<String, Value>;

/// The transaction's named arguments: what a guard reads and the arc keys
/// and amounts a firing moves.
pub type Bindings = BTreeMap<String, Value>;

/// The parsed type of a state; a token place is an unsigned scalar.
pub(crate) fn state_type(st: &State) -> ValueType {
    if st.is_token() {
        ValueType::Scalar("uint".into())
    } else {
        ValueType::parse(&st.typ)
    }
}

/// Refuses anything that is not a JSON value over `i64` integers: a
/// fraction, a float, an integer outside `i64`.
pub(crate) fn check_integers(v: &Value) -> Result<(), String> {
    match v {
        Value::Number(n) if n.is_i64() => Ok(()),
        Value::Number(n) => Err(format!("{n} is not an int64 integer")),
        Value::Object(m) => {
            for (k, e) in m {
                check_integers(e).map_err(|err| format!("{k}: {err}"))?;
            }
            Ok(())
        }
        Value::Array(a) => {
            for (i, e) in a.iter().enumerate() {
                check_integers(e).map_err(|err| format!("[{i}]: {err}"))?;
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

/// Whether `v` is a zero value: 0, false, "", the zero address, null, or an
/// object all of whose entries are zero. One rule for every type, so
/// canonical forms agree across implementations.
pub(crate) fn is_zero(v: &Value) -> bool {
    match v {
        Value::Null => true,
        Value::Number(n) => n.as_i64() == Some(0),
        Value::Bool(b) => !b,
        Value::String(s) => s.is_empty() || s == ZERO_ADDRESS,
        Value::Object(m) => m.values().all(is_zero),
        Value::Array(_) => false,
    }
}

/// Drops zero entries from objects, recursively.
pub(crate) fn canonical_value(v: &Value) -> Value {
    match v {
        Value::Object(m) => {
            let mut out = Map::new();
            for (k, e) in m {
                let c = canonical_value(e);
                if !is_zero(&c) {
                    out.insert(k.clone(), c);
                }
            }
            Value::Object(out)
        }
        _ => v.clone(),
    }
}

/// `m`'s canonical form: every place of the net present, holding its zero
/// value when `m` does not hold it (an opaque scalar, whose zero value is
/// not known, is left out instead), and within each place every zero entry
/// dropped.
pub fn canonical(net: &Net, m: &Marking) -> Marking {
    let mut out = Marking::new();
    for st in &net.schema.states {
        let t = state_type(st);
        let mut c = canonical_value(m.get(&st.id).unwrap_or(&Value::Null));
        if t.is_map() {
            if !c.is_object() {
                c = Value::Object(Map::new());
            }
        } else if is_zero(&c) {
            match t.zero_value() {
                Some(z) => c = z,
                None => continue,
            }
        }
        out.insert(st.id.clone(), c);
    }
    out
}

/// Every place known, token counts non-negative integers, data values of
/// their declared types (integer keys in canonical decimal).
pub(crate) fn check_marking(net: &Net, m: &Marking, side: &str) -> Result<(), Violation> {
    for (id, v) in m {
        let bad = |detail: String| {
            Violation::new(Kind::MalformedMarking, id, format!("{side}: {detail}"))
        };
        let st = net
            .schema
            .state_by_id(id)
            .ok_or_else(|| bad("no such place".into()))?;
        check_integers(v).map_err(bad)?;
        check_value(&state_type(st), v).map_err(bad)?;
    }
    Ok(())
}

pub(crate) fn check_value(t: &ValueType, v: &Value) -> Result<(), String> {
    if v.is_null() {
        return Ok(());
    }
    match t {
        ValueType::Map { key, elem } => {
            let obj = v
                .as_object()
                .ok_or_else(|| format!("want an object for {t}"))?;
            for (k, e) in obj {
                if int_keyed(key) && parse_int_key(k).is_none() {
                    return Err(format!("key {k:?} is not a canonical integer"));
                }
                check_value(elem, e).map_err(|err| format!("[{k}]: {err}"))?;
            }
            Ok(())
        }
        ValueType::Scalar(name) => match class_of(name) {
            LeafClass::Unsigned => match v.as_i64() {
                Some(n) if n >= 0 => Ok(()),
                Some(_) => Err("want a non-negative integer".into()),
                None => Err("want an integer".into()),
            },
            LeafClass::Signed => v
                .as_i64()
                .map(|_| ())
                .ok_or_else(|| "want an integer".into()),
            LeafClass::Address | LeafClass::String => {
                v.as_str().map(|_| ()).ok_or_else(|| "want a string".into())
            }
            LeafClass::Bool => v.as_bool().map(|_| ()).ok_or_else(|| "want a bool".into()),
            LeafClass::Opaque => Ok(()),
        },
    }
}
