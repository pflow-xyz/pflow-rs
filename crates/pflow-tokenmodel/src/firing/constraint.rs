//! Schema constraints, checked over a marking: the invariants a model
//! claims (`sum(balances) == totalSupply`), for tests and simulation. They
//! are not part of a firing's validity, and no backend checks them on chain.
//!
//! Grammar: an optional `forall v:` prefix, then a guard expression in
//! which `A => B` (at most once, at the top) means `!(A) || (B)`, and two
//! aggregates are built in:
//!
//! - `sum(x)`: the sum of every integer leaf of `x` (a place, or an index
//!   into one, or a place named as a string: `sum("balances")`);
//! - `count(x)`: the number of non-zero leaves of `x`.
//!
//! `forall v:` binds `v` to every key of every map the body indexes
//! directly by `v` (`balances[v]`, `tokenSupply[v]`), in the key type of
//! that map, and requires the body for each.

use std::collections::BTreeSet;

use serde_json::Value;

use super::eval::{eval_value, type_of};
use super::value::{int_keyed, ValueType};
use super::{canonical, Bindings, Marking};
use crate::guard::{self, Node};
use crate::schema::Schema;

/// Checks one constraint expression over a marking. `Ok(false)` is a
/// violation; `Err` a constraint that cannot be evaluated.
pub fn check(schema: &Schema, expr: &str, marking: &Marking) -> Result<bool, String> {
    let m = canonical(schema, marking);
    let (var, body) = match expr.trim().strip_prefix("forall ") {
        Some(rest) => {
            let (v, b) = rest
                .split_once(':')
                .ok_or_else(|| format!("forall without ':' in {expr:?}"))?;
            (Some(v.trim().to_string()), b.trim())
        }
        None => (None, expr.trim()),
    };
    let src = match body.split_once("=>") {
        Some((a, b)) => format!("!({}) || ({})", a.trim(), b.trim()),
        None => body.to_string(),
    };
    let node = guard::parse(&src).map_err(|e| format!("{expr:?}: {e}"))?;
    let Some(var) = var else {
        return holds(schema, &node, &m, &Bindings::new());
    };
    for key in domain(schema, &node, &var, &m)? {
        let mut b = Bindings::new();
        b.insert(var.clone(), key);
        if !holds(schema, &node, &m, &b)? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Every constraint of the schema that fails over `marking`, by id, with
/// the error for one that cannot be evaluated.
pub fn violations(schema: &Schema, marking: &Marking) -> Vec<(String, Option<String>)> {
    let mut out = Vec::new();
    for c in &schema.constraints {
        match check(schema, &c.expr, marking) {
            Ok(true) => {}
            Ok(false) => out.push((c.id.clone(), None)),
            Err(e) => out.push((c.id.clone(), Some(e))),
        }
    }
    out
}

fn domain(schema: &Schema, node: &Node, var: &str, m: &Marking) -> Result<Vec<Value>, String> {
    let mut keys: BTreeSet<String> = BTreeSet::new();
    let mut ints: BTreeSet<i64> = BTreeSet::new();
    let mut err = None;
    let none = Bindings::new();
    node.walk(&mut |n| {
        if let Node::Index { object, index } = n {
            if matches!(index.as_ref(), Node::Identifier(i) if i == var) {
                match eval_value(object, schema, m, &none) {
                    Ok(Value::Object(map)) => {
                        let int = matches!(type_of(object, schema, &none),
                            Some(ValueType::Map { key, .. }) if int_keyed(&key));
                        for k in map.keys() {
                            match (int, k.parse::<i64>()) {
                                (true, Ok(i)) => {
                                    ints.insert(i);
                                }
                                _ => {
                                    keys.insert(k.clone());
                                }
                            }
                        }
                    }
                    Ok(v) => err = Some(format!("forall {var}: {object} is {v}, not a map")),
                    Err(e) => err = Some(e),
                }
            }
        }
    });
    if let Some(e) = err {
        return Err(e);
    }
    Ok(ints
        .into_iter()
        .map(Value::from)
        .chain(keys.into_iter().map(Value::from))
        .collect())
}

fn holds(schema: &Schema, node: &Node, m: &Marking, b: &Bindings) -> Result<bool, String> {
    let reduced = aggregates(schema, node, m, b)?;
    match eval_value(&reduced, schema, m, b)? {
        Value::Bool(v) => Ok(v),
        v => Err(format!("constraint evaluated to {v}, not a bool")),
    }
}

/// Replaces `sum(x)` and `count(x)` by their values.
fn aggregates(schema: &Schema, node: &Node, m: &Marking, b: &Bindings) -> Result<Node, String> {
    let r = |n: &Node| aggregates(schema, n, m, b);
    Ok(match node {
        Node::Call { func, args } if func == "sum" || func == "count" => {
            let [arg] = args.as_slice() else {
                return Err(format!("{func}() takes one argument"));
            };
            let v = match arg {
                Node::Str(place) => m
                    .get(place)
                    .cloned()
                    .ok_or_else(|| format!("{func}(\"{place}\"): no such place"))?,
                _ => eval_value(&r(arg)?, schema, m, b)?,
            };
            let mut acc: i64 = 0;
            leaves(&v, &mut |leaf| {
                if func == "sum" {
                    acc = acc.saturating_add(leaf.as_i64().unwrap_or(0));
                } else if !super::value::is_zero(leaf) {
                    acc += 1;
                }
            });
            Node::Number(acc)
        }
        Node::Binary { op, left, right } => Node::Binary {
            op: op.clone(),
            left: Box::new(r(left)?),
            right: Box::new(r(right)?),
        },
        Node::Unary { op, operand } => Node::Unary {
            op: op.clone(),
            operand: Box::new(r(operand)?),
        },
        Node::Index { object, index } => Node::Index {
            object: Box::new(r(object)?),
            index: Box::new(r(index)?),
        },
        Node::Field { object, field } => Node::Field {
            object: Box::new(r(object)?),
            field: field.clone(),
        },
        other => other.clone(),
    })
}

fn leaves(v: &Value, f: &mut dyn FnMut(&Value)) {
    match v {
        Value::Object(m) => m.values().for_each(|e| leaves(e, f)),
        other => f(other),
    }
}
