//! Guards evaluated natively over JSON markings, with CEL's semantics.
//!
//! This is what [`crate::Runtime`] runs guards with, and it is written to
//! answer exactly what pflow-cel's CEL translation answers (the
//! conformance vectors hold the two to it):
//!
//! - integers are `int64`; `+ - * / %` and unary `-` are checked, and
//!   overflow or division by zero is an error, as in cel-go and cel-rust;
//! - `&&` and `||` are commutative over errors: `false && error` and
//!   `error && false` are both `false`, as the CEL spec says;
//! - `==`/`!=` between values of different types is `false`/`true`
//!   (heterogeneous equality); ordering needs two integers, two strings or
//!   two bools;
//! - a read of a map key the map does not hold yields the element type's
//!   zero (a struct's zero has every field), and a read of a struct field
//!   the value does not hold yields the field's zero, when the schema says
//!   the type; otherwise it is an error ("no such key");
//! - `address(n)` takes a non-negative integer literal; `len(x)` is CEL's
//!   `size`.
//!
//! [`portable`] is the rule for what a guard may contain at all: the same
//! one pflow-cel's translator applies, so a guard either evaluates the
//! same way everywhere or is refused everywhere (`guard_untranslatable`).

use serde_json::Value;

use super::value::{full_zero, int_keyed, state_type, ValueType};
use super::{Bindings, Marking};
use crate::guard::Node;
use crate::schema::Schema;

/// The words CEL's grammar keeps, which an identifier or a field name may
/// not be.
pub const CEL_RESERVED: &[&str] = &[
    "true",
    "false",
    "null",
    "in",
    "as",
    "break",
    "const",
    "continue",
    "else",
    "for",
    "function",
    "if",
    "import",
    "let",
    "loop",
    "package",
    "namespace",
    "return",
    "var",
    "void",
    "while",
];

/// The binary operators a portable guard may use.
pub const CEL_BINARY: &[&str] = &[
    "&&", "||", "==", "!=", "<", "<=", ">", ">=", "+", "-", "*", "/", "%",
];

/// Why a guard is not portable: it has no CEL form (a float literal, a
/// function no validator has, a reserved word, a control character in a
/// string). `Ok(())` when every node is portable.
pub fn portable(node: &Node) -> Result<(), String> {
    let mut bad: Option<String> = None;
    node.walk(&mut |n| {
        if bad.is_some() {
            return;
        }
        bad = match n {
            Node::Binary { op, .. } if !CEL_BINARY.contains(&op.as_str()) => {
                Some(format!("operator {op:?}"))
            }
            Node::Unary { op, .. } if op != "!" && op != "-" => Some(format!("operator {op:?}")),
            Node::Field { field, .. } if CEL_RESERVED.contains(&field.as_str()) => {
                Some(format!("field {field:?} is a CEL reserved word"))
            }
            Node::Identifier(name) if CEL_RESERVED.contains(&name.as_str()) => {
                Some(format!("identifier {name:?} is a CEL reserved word"))
            }
            Node::Float(f) => Some(format!("float literal {f} (guards compute in integers)")),
            Node::Call { func, args } => match (func.as_str(), args.as_slice()) {
                ("address", [Node::Number(n)]) if *n >= 0 => None,
                ("address", _) => Some("address() takes one non-negative integer literal".into()),
                ("len", [_]) => None,
                ("len", _) => Some("len() takes one argument".into()),
                _ => Some(format!(
                    "function {func}() (CEL has no such function; a validator cannot call contract code)"
                )),
            },
            Node::Str(s) => s
                .chars()
                .find(|c| ((*c as u32) < 0x20 && !matches!(c, '\n' | '\r' | '\t')) || *c as u32 == 0x7f)
                .map(|c| format!("control character U+{:04X} in a string literal", c as u32)),
            _ => None,
        };
    });
    match bad {
        Some(r) => Err(r),
        None => Ok(()),
    }
}

/// The static type of an expression when the schema says it: a data state
/// named by an identifier, an index into one, or a field of a struct.
pub fn type_of(node: &Node, schema: &Schema, bindings: &Bindings) -> Option<ValueType> {
    match node {
        Node::Identifier(name) if !bindings.contains_key(name) => {
            schema.state_by_id(name).map(state_type)
        }
        Node::Index { object, .. } => match type_of(object, schema, bindings)? {
            ValueType::Map { elem, .. } => Some(*elem),
            ValueType::Scalar(_) => None,
        },
        Node::Field { object, field } => match type_of(object, schema, bindings)? {
            ValueType::Scalar(n) => schema
                .struct_type(&n)?
                .fields
                .iter()
                .find(|f| &f.name == field)
                .map(|f| ValueType::parse(&f.typ)),
            ValueType::Map { .. } => None,
        },
        _ => None,
    }
}

/// Evaluates a portable guard over a canonical marking and the bindings,
/// requiring a bool. `Err` is CEL's evaluation error (`guard_error`).
pub fn eval_guard(
    node: &Node,
    schema: &Schema,
    m: &Marking,
    bindings: &Bindings,
) -> Result<bool, String> {
    let cx = Cx {
        schema,
        m,
        bindings,
    };
    match cx.eval(node)? {
        Value::Bool(b) => Ok(b),
        v => Err(format!("guard evaluated to {v}, not a bool")),
    }
}

/// Evaluates an expression of any type (a constraint's `sum` argument).
pub fn eval_value(
    node: &Node,
    schema: &Schema,
    m: &Marking,
    bindings: &Bindings,
) -> Result<Value, String> {
    Cx {
        schema,
        m,
        bindings,
    }
    .eval(node)
}

struct Cx<'a> {
    schema: &'a Schema,
    m: &'a Marking,
    bindings: &'a Bindings,
}

fn int(v: &Value) -> Option<i64> {
    v.as_i64()
}

fn kind(v: &Value) -> u8 {
    match v {
        Value::Null => 0,
        Value::Bool(_) => 1,
        Value::Number(_) => 2,
        Value::String(_) => 3,
        Value::Array(_) => 4,
        Value::Object(_) => 5,
    }
}

impl Cx<'_> {
    fn eval(&self, node: &Node) -> Result<Value, String> {
        match node {
            Node::Bool(b) => Ok(Value::Bool(*b)),
            Node::Number(n) => Ok(Value::from(*n)),
            Node::Float(f) => Err(format!("float literal {f}")),
            Node::Str(s) => Ok(Value::from(s.clone())),
            Node::Identifier(name) => self
                .bindings
                .get(name)
                .or_else(|| self.m.get(name))
                .cloned()
                .ok_or_else(|| format!("undeclared reference to '{name}'")),
            Node::Index { object, index } => {
                let obj = self.eval(object)?;
                let key = self.eval(index)?;
                let t = type_of(object, self.schema, self.bindings);
                let Value::Object(map) = &obj else {
                    return Err(format!("cannot index {obj}"));
                };
                let found = match (&t, &key) {
                    (Some(ValueType::Map { key: kt, .. }), Value::Number(n)) if int_keyed(kt) => {
                        map.get(&n.to_string())
                    }
                    (Some(ValueType::Map { key: kt, .. }), Value::String(s)) if !int_keyed(kt) => {
                        map.get(s)
                    }
                    (Some(ValueType::Map { .. }), _) => None,
                    (_, Value::String(s)) => map.get(s),
                    _ => None,
                };
                match (found, t) {
                    (Some(v), _) => Ok(v.clone()),
                    (None, Some(ValueType::Map { elem, .. })) => {
                        full_zero(self.schema, &elem).ok_or_else(|| format!("no such key: {key}"))
                    }
                    (None, _) => Err(format!("no such key: {key}")),
                }
            }
            Node::Field { object, field } => {
                let obj = self.eval(object)?;
                let Value::Object(map) = &obj else {
                    return Err(format!("cannot read .{field} of {obj}"));
                };
                if let Some(v) = map.get(field) {
                    return Ok(v.clone());
                }
                let ft = type_of(node, self.schema, self.bindings);
                ft.and_then(|t| full_zero(self.schema, &t))
                    .ok_or_else(|| format!("no such key: {field}"))
            }
            Node::Call { func, args } => match (func.as_str(), args.as_slice()) {
                ("address", [Node::Number(n)]) if *n >= 0 => Ok(Value::from(format!("0x{n:040x}"))),
                ("len", [a]) => match self.eval(a)? {
                    Value::String(s) => Ok(Value::from(s.chars().count() as i64)),
                    Value::Object(m) => Ok(Value::from(m.len() as i64)),
                    Value::Array(a) => Ok(Value::from(a.len() as i64)),
                    v => Err(format!("no size for {v}")),
                },
                _ => Err(format!("unknown function {func}")),
            },
            Node::Unary { op, operand } => {
                let v = self.eval(operand)?;
                match (op.as_str(), &v) {
                    ("!", Value::Bool(b)) => Ok(Value::Bool(!b)),
                    ("-", Value::Number(_)) => int(&v)
                        .and_then(i64::checked_neg)
                        .map(Value::from)
                        .ok_or_else(|| "overflow in negation".to_string()),
                    _ => Err(format!("no overload for {op}{v}")),
                }
            }
            Node::Binary { op, left, right } if op == "&&" || op == "||" => {
                let stop = op == "||"; // the value that decides
                let l = self.eval(left).and_then(|v| match v {
                    Value::Bool(b) => Ok(b),
                    v => Err(format!("no overload for {v} {op}")),
                });
                if l == Ok(stop) {
                    return Ok(Value::Bool(stop));
                }
                let r = self.eval(right).and_then(|v| match v {
                    Value::Bool(b) => Ok(b),
                    v => Err(format!("no overload for {op} {v}")),
                });
                match (l, r) {
                    (_, Ok(b)) if b == stop => Ok(Value::Bool(stop)),
                    (Err(e), _) | (_, Err(e)) => Err(e),
                    (Ok(_), Ok(b)) => Ok(Value::Bool(b)),
                }
            }
            Node::Binary { op, left, right } => {
                let l = self.eval(left)?;
                let r = self.eval(right)?;
                binary(op, &l, &r)
            }
        }
    }
}

fn binary(op: &str, l: &Value, r: &Value) -> Result<Value, String> {
    let ovf = || format!("overflow: {l} {op} {r}");
    match op {
        "==" | "!=" => {
            let eq = kind(l) == kind(r) && l == r;
            Ok(Value::Bool(if op == "==" { eq } else { !eq }))
        }
        "<" | "<=" | ">" | ">=" => {
            let ord = match (l, r) {
                (Value::Number(_), Value::Number(_)) => int(l).cmp(&int(r)),
                (Value::String(a), Value::String(b)) => a.as_bytes().cmp(b.as_bytes()),
                (Value::Bool(a), Value::Bool(b)) => a.cmp(b),
                _ => return Err(format!("no overload for {l} {op} {r}")),
            };
            use std::cmp::Ordering::*;
            Ok(Value::Bool(match op {
                "<" => ord == Less,
                "<=" => ord != Greater,
                ">" => ord == Greater,
                _ => ord != Less,
            }))
        }
        "+" if l.is_string() && r.is_string() => Ok(Value::from(format!(
            "{}{}",
            l.as_str().unwrap(),
            r.as_str().unwrap()
        ))),
        "+" | "-" | "*" | "/" | "%" => {
            let (Some(a), Some(b)) = (int(l), int(r)) else {
                return Err(format!("no overload for {l} {op} {r}"));
            };
            let v = match op {
                "+" => a.checked_add(b).ok_or_else(ovf)?,
                "-" => a.checked_sub(b).ok_or_else(ovf)?,
                "*" => a.checked_mul(b).ok_or_else(ovf)?,
                "/" if b == 0 => return Err(format!("division by zero: {l} / 0")),
                "/" => a.checked_div(b).ok_or_else(ovf)?,
                _ if b == 0 => return Err(format!("remainder by zero: {l} % 0")),
                _ => a.checked_rem(b).ok_or_else(ovf)?,
            };
            Ok(Value::from(v))
        }
        _ => Err(format!("operator {op}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::guard::parse;

    fn ev(src: &str, b: &[(&str, Value)]) -> Result<bool, String> {
        let bindings: Bindings = b.iter().map(|(k, v)| (k.to_string(), v.clone())).collect();
        eval_guard(
            &parse(src).unwrap(),
            &Schema::new("t"),
            &Marking::new(),
            &bindings,
        )
    }

    #[test]
    fn cel_semantics() {
        assert_eq!(ev("false && (1 / 0 == 1)", &[]), Ok(false));
        assert_eq!(ev("(1 / 0 == 1) && false", &[]), Ok(false));
        assert_eq!(ev("(1 / 0 == 1) || true", &[]), Ok(true));
        assert!(ev("(1 / 0 == 1) || false", &[]).is_err());
        assert!(ev("x + 1 > 0", &[("x", Value::from(i64::MAX))]).is_err());
        assert_eq!(ev("x - 1 < 0", &[("x", Value::from(0))]), Ok(true));
        assert_eq!(ev("1 == 'a'", &[]), Ok(false));
        assert_eq!(ev("'a' < 'b' && len('abc') == 3", &[]), Ok(true));
        assert!(ev("5 % 0 == 0", &[]).is_err());
        assert!(portable(&parse("a > 0.5").unwrap()).is_err());
        assert!(portable(&parse("maxWithdraw(owner) > 0").unwrap()).is_err());
        assert!(portable(&parse("var > 0").unwrap()).is_err());
    }
}
