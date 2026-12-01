//! Guard evaluation with **contract semantics**.
//!
//! This is not a port of go-pflow's `guard.Eval`, and it does not give the
//! same answers. go-pflow evaluates over `float64` (`7 / 2` is 3.5, a
//! missing map key reads as the number 0 whatever the map holds, a number is
//! truthy). This evaluator answers what a compiled contract answers:
//!
//! - numbers are unsigned integers ([`Value::Uint`], `u128`), and every
//!   operation is checked: underflow, overflow and division by zero are
//!   [`EvalError::Arithmetic`], which a contract reports as a revert;
//! - addresses ([`Value::Address`]) and booleans are their own types, so
//!   `owners[t] == address(0)` compares an address with an address and an
//!   unset entry of an address map reads as the zero address, not 0;
//! - `&&`/`||`/`!` need booleans (Solidity has no truthiness) and
//!   short-circuit;
//! - a decimal literal is [`EvalError::Unsupported`]: there is no
//!   fractional uint.
//!
//! Storage is reached through an [`Env`]: it resolves identifiers, indexing,
//! fields and calls, so the caller decides where state lives (a snapshot, a
//! test machine) and what an unset entry reads as. `u128` rather than
//! `uint256` is a deliberate limit: every value a test or simulation drives
//! here fits, and a value that would not is an `Arithmetic` error rather
//! than a wrapped one.

use std::collections::BTreeMap;
use std::fmt;

use super::parser::Node;

/// A 20-byte account address.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct Address(pub [u8; 20]);

impl Address {
    pub const ZERO: Address = Address([0; 20]);

    /// The address whose low bytes are `n` (`address(n)` in Solidity).
    pub fn from_u128(n: u128) -> Self {
        let mut b = [0u8; 20];
        b[4..].copy_from_slice(&n.to_be_bytes());
        Address(b)
    }

    pub fn is_zero(&self) -> bool {
        *self == Self::ZERO
    }
}

impl fmt::Display for Address {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "0x")?;
        for b in self.0 {
            write!(f, "{b:02x}")?;
        }
        Ok(())
    }
}

/// A value a guard computes with.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Value {
    Uint(u128),
    Bool(bool),
    Address(Address),
    Str(String),
    /// A struct value, by field name.
    Struct(BTreeMap<String, Value>),
    /// A partly-indexed storage reference (`allowances[owner]`, before the
    /// second key): the [`Env`] that made it is the one that indexes it.
    Ref {
        root: String,
        keys: Vec<Value>,
    },
}

impl Value {
    fn kind(&self) -> &'static str {
        match self {
            Value::Uint(_) => "uint",
            Value::Bool(_) => "bool",
            Value::Address(_) => "address",
            Value::Str(_) => "string",
            Value::Struct(_) => "struct",
            Value::Ref { .. } => "mapping",
        }
    }
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Value::Uint(n) => write!(f, "{n}"),
            Value::Bool(b) => write!(f, "{b}"),
            Value::Address(a) => write!(f, "{a}"),
            Value::Str(s) => write!(f, "{s:?}"),
            Value::Struct(m) => {
                write!(f, "{{")?;
                for (i, (k, v)) in m.iter().enumerate() {
                    if i > 0 {
                        write!(f, ", ")?;
                    }
                    write!(f, "{k}: {v}")?;
                }
                write!(f, "}}")
            }
            Value::Ref { root, keys } => {
                write!(f, "{root}")?;
                for k in keys {
                    write!(f, "[{k}]")?;
                }
                Ok(())
            }
        }
    }
}

/// Why an evaluation did not produce a value.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EvalError {
    /// Checked arithmetic failed (underflow, overflow, division by zero):
    /// the compiled contract reverts here.
    #[error("arithmetic error: {0}")]
    Arithmetic(String),
    /// Operand types do not fit the operator.
    #[error("type error: {0}")]
    Type(String),
    /// A name the environment does not know.
    #[error("unknown identifier: {0}")]
    UnknownIdentifier(String),
    /// A function the environment does not define.
    #[error("unknown function: {0}")]
    UnknownFunction(String),
    /// Valid guard syntax with no contract meaning (a decimal literal).
    #[error("unsupported: {0}")]
    Unsupported(String),
}

/// Where a guard's names, storage and functions come from.
pub trait Env {
    /// The value of a bare identifier: a parameter, `caller`, or a state.
    fn ident(&self, name: &str) -> Result<Value, EvalError>;

    /// `object[index]`. The default refuses; an environment with mappings
    /// returns either the stored value or a longer [`Value::Ref`].
    fn index(&self, object: &Value, index: &Value) -> Result<Value, EvalError> {
        Err(EvalError::Type(format!(
            "cannot index {} with {}",
            object.kind(),
            index.kind()
        )))
    }

    /// `object.field`. The default reads a [`Value::Struct`].
    fn field(&self, object: &Value, field: &str) -> Result<Value, EvalError> {
        match object {
            Value::Struct(m) => m
                .get(field)
                .cloned()
                .ok_or_else(|| EvalError::Type(format!("no field {field}"))),
            v => Err(EvalError::Type(format!(
                "cannot read .{field} of {}",
                v.kind()
            ))),
        }
    }

    /// `func(args)`. The default knows only [`builtin_address`].
    fn call(&self, func: &str, args: &[Value]) -> Result<Value, EvalError> {
        match func {
            "address" => builtin_address(args),
            _ => Err(EvalError::UnknownFunction(func.to_string())),
        }
    }
}

/// `address(n)`: the address with low bytes `n`.
pub fn builtin_address(args: &[Value]) -> Result<Value, EvalError> {
    match args {
        [Value::Uint(n)] => Ok(Value::Address(Address::from_u128(*n))),
        [Value::Address(a)] => Ok(Value::Address(*a)),
        _ => Err(EvalError::Type("address() takes one number".into())),
    }
}

/// Evaluates `node` in `env`.
pub fn eval(node: &Node, env: &dyn Env) -> Result<Value, EvalError> {
    match node {
        Node::Bool(b) => Ok(Value::Bool(*b)),
        Node::Number(n) => u128::try_from(*n)
            .map(Value::Uint)
            .map_err(|_| EvalError::Arithmetic(format!("{n} is negative"))),
        Node::Float(v) => Err(EvalError::Unsupported(format!(
            "decimal literal {v} has no unsigned-integer value"
        ))),
        Node::Str(s) => Ok(Value::Str(s.clone())),
        Node::Identifier(name) => env.ident(name),
        Node::Index { object, index } => {
            let o = eval(object, env)?;
            let i = eval(index, env)?;
            env.index(&o, &i)
        }
        Node::Field { object, field } => {
            let o = eval(object, env)?;
            env.field(&o, field)
        }
        Node::Call { func, args } => {
            let vals = args
                .iter()
                .map(|a| eval(a, env))
                .collect::<Result<Vec<_>, _>>()?;
            env.call(func, &vals)
        }
        Node::Unary { op, operand } => match (op.as_str(), eval(operand, env)?) {
            ("!", Value::Bool(b)) => Ok(Value::Bool(!b)),
            ("-", Value::Uint(0)) => Ok(Value::Uint(0)),
            ("-", Value::Uint(n)) => Err(EvalError::Arithmetic(format!("-{n} is negative"))),
            (op, v) => Err(EvalError::Type(format!("{op} of {}", v.kind()))),
        },
        Node::Binary { op, left, right } if op == "&&" || op == "||" => {
            let l = eval_bool(left, env, op)?;
            if (op == "&&" && !l) || (op == "||" && l) {
                return Ok(Value::Bool(l));
            }
            Ok(Value::Bool(eval_bool(right, env, op)?))
        }
        Node::Binary { op, left, right } => {
            let l = eval(left, env)?;
            let r = eval(right, env)?;
            binary(op, &l, &r)
        }
    }
}

/// Evaluates `node` and requires a boolean, as a guard must.
pub fn eval_guard(node: &Node, env: &dyn Env) -> Result<bool, EvalError> {
    match eval(node, env)? {
        Value::Bool(b) => Ok(b),
        v => Err(EvalError::Type(format!(
            "guard evaluated to {}, not bool",
            v.kind()
        ))),
    }
}

fn eval_bool(node: &Node, env: &dyn Env, op: &str) -> Result<bool, EvalError> {
    match eval(node, env)? {
        Value::Bool(b) => Ok(b),
        v => Err(EvalError::Type(format!(
            "operand of {op} is {}, not bool",
            v.kind()
        ))),
    }
}

fn binary(op: &str, l: &Value, r: &Value) -> Result<Value, EvalError> {
    use Value::*;
    let arith = |m: &str| EvalError::Arithmetic(format!("{l} {op} {r}: {m}"));
    match (op, l, r) {
        ("+", Uint(a), Uint(b)) => a.checked_add(*b).map(Uint).ok_or_else(|| arith("overflow")),
        ("-", Uint(a), Uint(b)) => a
            .checked_sub(*b)
            .map(Uint)
            .ok_or_else(|| arith("underflow")),
        ("*", Uint(a), Uint(b)) => a.checked_mul(*b).map(Uint).ok_or_else(|| arith("overflow")),
        ("/", Uint(a), Uint(b)) => a
            .checked_div(*b)
            .map(Uint)
            .ok_or_else(|| arith("division by zero")),
        ("%", Uint(a), Uint(b)) => a
            .checked_rem(*b)
            .map(Uint)
            .ok_or_else(|| arith("division by zero")),
        (">", Uint(a), Uint(b)) => Ok(Bool(a > b)),
        ("<", Uint(a), Uint(b)) => Ok(Bool(a < b)),
        (">=", Uint(a), Uint(b)) => Ok(Bool(a >= b)),
        ("<=", Uint(a), Uint(b)) => Ok(Bool(a <= b)),
        ("==" | "!=", a, b) if same_kind(a, b) => {
            let eq = a == b;
            Ok(Bool(if op == "==" { eq } else { !eq }))
        }
        _ => Err(EvalError::Type(format!("{} {op} {}", l.kind(), r.kind()))),
    }
}

fn same_kind(a: &Value, b: &Value) -> bool {
    matches!(
        (a, b),
        (Value::Uint(_), Value::Uint(_))
            | (Value::Bool(_), Value::Bool(_))
            | (Value::Address(_), Value::Address(_))
            | (Value::Str(_), Value::Str(_))
    )
}

/// An [`Env`] over a flat map of bound names; no storage. Handy for guards
/// over parameters only, and in tests.
#[derive(Debug, Clone, Default)]
pub struct Bindings(pub BTreeMap<String, Value>);

impl Bindings {
    pub fn with(mut self, name: &str, v: Value) -> Self {
        self.0.insert(name.to_string(), v);
        self
    }
}

impl Env for Bindings {
    fn ident(&self, name: &str) -> Result<Value, EvalError> {
        self.0
            .get(name)
            .cloned()
            .ok_or_else(|| EvalError::UnknownIdentifier(name.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::guard::parse;

    fn ev(src: &str, env: &dyn Env) -> Result<Value, EvalError> {
        eval(&parse(src).unwrap(), env)
    }

    #[test]
    fn arithmetic_is_checked() {
        let b = Bindings::default()
            .with("a", Value::Uint(3))
            .with("b", Value::Uint(5));
        assert_eq!(ev("a + b * 2", &b), Ok(Value::Uint(13)));
        assert_eq!(ev("b / a", &b), Ok(Value::Uint(1)));
        assert!(matches!(ev("a - b", &b), Err(EvalError::Arithmetic(_))));
        assert!(matches!(ev("a / 0", &b), Err(EvalError::Arithmetic(_))));
        assert!(matches!(ev("a * 1.5", &b), Err(EvalError::Unsupported(_))));
    }

    #[test]
    fn types_do_not_mix() {
        let b = Bindings::default()
            .with("to", Value::Address(Address::from_u128(2)))
            .with("n", Value::Uint(0))
            .with("t", Value::Bool(true));
        assert_eq!(ev("to != address(0)", &b), Ok(Value::Bool(true)));
        assert_eq!(ev("address(2) == to", &b), Ok(Value::Bool(true)));
        assert!(matches!(ev("to == 0", &b), Err(EvalError::Type(_))));
        assert!(matches!(ev("n && t", &b), Err(EvalError::Type(_))));
        assert_eq!(ev("!t || n > 0", &b), Ok(Value::Bool(false)));
    }

    #[test]
    fn short_circuit_skips_the_failing_side() {
        let b = Bindings::default().with("n", Value::Uint(0));
        assert_eq!(ev("n > 0 && (1 - 2) > 0", &b), Ok(Value::Bool(false)));
        assert_eq!(ev("n == 0 || missing", &b), Ok(Value::Bool(true)));
        assert!(matches!(
            ev("n == 1 || missing", &b),
            Err(EvalError::UnknownIdentifier(_))
        ));
    }

    #[test]
    fn address_display() {
        assert_eq!(
            Address::from_u128(0xbeef).to_string(),
            "0x000000000000000000000000000000000000beef"
        );
    }
}
