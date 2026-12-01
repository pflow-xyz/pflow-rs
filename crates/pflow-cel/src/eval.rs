//! Evaluating CEL guards with cel-rust.

use std::collections::HashMap;
use std::sync::Arc;

use cel::objects::Key;
use cel::{Context, Program};
use pflow_tokenmodel::firing::value::{int_keyed, state_type, ValueType};
use pflow_tokenmodel::firing::{GuardEvaluator, GuardOutcome};
use pflow_tokenmodel::guard::Node;
use pflow_tokenmodel::Schema;
use serde_json::Value;

use crate::translate::{guard_to_cel, zero_cel};
use crate::{Bindings, Marking, Net};

/// Evaluates CEL source over an activation (names to values as
/// [`activation`] builds them) and requires a bool. CEL has no loops or
/// recursion, so evaluation is bounded by the expression's size.
///
/// cel-rust's parser recurses once per nesting level, and an unoptimized
/// build spends a lot of stack on each: the nested zero-default lookups a
/// two-level ACL read translates to (`roles[roleAdmin[role]][caller]`)
/// overflow a test thread's 2 MiB. A long program is therefore compiled and
/// run on a thread of its own with a large stack.
pub fn eval_cel(source: &str, activation: &[(String, cel::Value)]) -> Result<bool, String> {
    const LONG: usize = 256;
    if source.len() <= LONG {
        return eval_here(source, activation);
    }
    std::thread::scope(|sc| {
        std::thread::Builder::new()
            .stack_size(256 << 20)
            .spawn_scoped(sc, || eval_here(source, activation))
            .map_err(|e| e.to_string())?
            .join()
            .map_err(|_| "CEL evaluation panicked".to_string())?
    })
}

fn eval_here(source: &str, activation: &[(String, cel::Value)]) -> Result<bool, String> {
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
/// marking as a variable (integer-keyed maps with integer keys, a declared
/// struct with every field, missing ones at their zero).
pub fn activation(net: &Net, m: &Marking, bindings: &Bindings) -> Vec<(String, cel::Value)> {
    activation_in(&net.schema, m, bindings)
}

fn activation_in(schema: &Schema, m: &Marking, bindings: &Bindings) -> Vec<(String, cel::Value)> {
    let mut out: Vec<(String, cel::Value)> = bindings
        .iter()
        .map(|(k, v)| (k.clone(), to_cel(schema, v, None)))
        .collect();
    for st in &schema.states {
        if let Some(v) = m.get(&st.id) {
            out.push((st.id.clone(), to_cel(schema, v, Some(&state_type(st)))));
        }
    }
    out
}

/// The CEL zero of a scalar type, as a value (a struct's zero has every
/// field).
fn zero_value(schema: &Schema, t: &ValueType) -> Option<cel::Value> {
    let src = zero_cel(schema, t)?;
    let p = Program::compile(&src).ok()?;
    p.execute(&Context::default()).ok()
}

fn to_cel(schema: &Schema, v: &Value, t: Option<&ValueType>) -> cel::Value {
    match v {
        Value::Null => cel::Value::Null,
        Value::Bool(b) => cel::Value::Bool(*b),
        Value::Number(n) => cel::Value::Int(n.as_i64().unwrap_or(0)),
        Value::String(s) => cel::Value::String(Arc::new(s.clone())),
        Value::Array(a) => cel::Value::List(Arc::new(
            a.iter().map(|e| to_cel(schema, e, None)).collect(),
        )),
        Value::Object(obj) => {
            if let Some(ValueType::Scalar(name)) = t {
                if let Some(st) = schema.struct_type(name) {
                    let mut out: HashMap<Key, cel::Value> = HashMap::new();
                    for f in &st.fields {
                        let ft = ValueType::parse(&f.typ);
                        let fv = match obj.get(&f.name) {
                            Some(e) => to_cel(schema, e, Some(&ft)),
                            None => zero_value(schema, &ft).unwrap_or(cel::Value::Null),
                        };
                        out.insert(Key::String(Arc::new(f.name.clone())), fv);
                    }
                    return cel::Value::Map(out.into());
                }
            }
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
                out.insert(key, to_cel(schema, e, elem));
            }
            cel::Value::Map(out.into())
        }
    }
}

/// The CEL guard evaluator: a desugared guard (or access conjunct)
/// translated by [`guard_to_cel`] and run on cel-rust.
#[derive(Debug, Clone, Copy, Default)]
pub struct Cel;

impl GuardEvaluator for Cel {
    fn evaluate(&self, schema: &Schema, node: &Node, m: &Marking, b: &Bindings) -> GuardOutcome {
        let src = match guard_to_cel(node, schema) {
            Ok(s) => s,
            Err(e) => return GuardOutcome::Untranslatable(e.to_string()),
        };
        match eval_cel(&src, &activation_in(schema, m, b)) {
            Ok(true) => GuardOutcome::True,
            Ok(false) => GuardOutcome::False(src),
            Err(e) => GuardOutcome::Error(e),
        }
    }
}
