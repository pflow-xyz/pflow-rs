//! Evaluating CEL guards with cel-rust.

use std::collections::HashMap;
use std::sync::Arc;

use cel::objects::Key;
use cel::{Context, Program};
use serde_json::Value;

use crate::marking::{state_type, Bindings, Marking, Net};
use crate::translate::action_guard_cel;
use crate::types::{int_keyed, ValueType};
use crate::{Kind, Violation};

/// Evaluates CEL source over an activation (names to values as
/// [`activation`] builds them) and requires a bool. CEL has no loops or
/// recursion, so evaluation is bounded by the expression's size.
pub fn eval_cel(source: &str, activation: &[(String, cel::Value)]) -> Result<bool, String> {
    let program = Program::compile(source).map_err(|e| e.to_string())?;
    let mut ctx = Context::default();
    for (name, v) in activation {
        ctx.add_variable_from_value(name.clone(), v.clone());
    }
    match program.execute(&ctx).map_err(|e| e.to_string())? {
        cel::Value::Bool(b) => Ok(b),
        other => Err(format!("guard evaluated to {other:?}, not a bool")),
    }
}

/// What a guard sees: every binding, and every place of the canonical
/// marking as a variable (integer-keyed maps with integer keys).
pub fn activation(net: &Net, m: &Marking, bindings: &Bindings) -> Vec<(String, cel::Value)> {
    let mut out: Vec<(String, cel::Value)> = bindings
        .iter()
        .map(|(k, v)| (k.clone(), to_cel(v, None)))
        .collect();
    for st in &net.schema.states {
        if let Some(v) = m.get(&st.id) {
            out.push((st.id.clone(), to_cel(v, Some(&state_type(st)))));
        }
    }
    out
}

fn to_cel(v: &Value, t: Option<&ValueType>) -> cel::Value {
    match v {
        Value::Null => cel::Value::Null,
        Value::Bool(b) => cel::Value::Bool(*b),
        Value::Number(n) => cel::Value::Int(n.as_i64().unwrap_or(0)),
        Value::String(s) => cel::Value::String(Arc::new(s.clone())),
        Value::Array(a) => cel::Value::List(Arc::new(a.iter().map(|e| to_cel(e, None)).collect())),
        Value::Object(obj) => {
            let (int_keys, elem) = match t {
                Some(ValueType::Map { key, elem }) => (int_keyed(key), Some(elem.as_ref())),
                _ => (false, None),
            };
            let mut out: HashMap<Key, cel::Value> = HashMap::with_capacity(obj.len());
            for (k, e) in obj {
                let key = if int_keys {
                    Key::Int(k.parse().unwrap_or(0))
                } else {
                    Key::String(Arc::new(k.clone()))
                };
                out.insert(key, to_cel(e, elem));
            }
            cel::Value::Map(out.into())
        }
    }
}

pub(crate) fn check_guard(
    net: &Net,
    m: &Marking,
    transition: &str,
    bindings: &Bindings,
) -> Result<(), Violation> {
    let src = match action_guard_cel(&net.schema, transition) {
        Ok(None) => return Ok(()),
        Ok(Some(src)) => src,
        Err(e) => {
            return Err(Violation::new(
                Kind::GuardUntranslatable,
                transition,
                e.to_string(),
            ))
        }
    };
    match eval_cel(&src, &activation(net, m, bindings)) {
        Ok(true) => Ok(()),
        Ok(false) => Err(Violation::new(Kind::GuardFalse, transition, src)),
        Err(e) => Err(Violation::new(Kind::GuardError, transition, e)),
    }
}
