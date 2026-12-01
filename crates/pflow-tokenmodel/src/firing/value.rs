//! State value types: the schema's type strings (`uint256`,
//! `map[address]map[address]uint256`, a declared struct), parsed, their
//! zero values, and the canonical form of a marking.
//!
//! Ported from pflow-cel's `types.rs` and `marking.rs` (which now use this
//! module), adding `bytes32` and declared struct types.

use serde_json::{Map, Value};

use crate::schema::{Schema, State};

/// The zero address: what `address(0)` is and what an address-valued map
/// yields for a key it does not hold.
pub const ZERO_ADDRESS: &str = "0x0000000000000000000000000000000000000000";
/// The zero bytes32: `DEFAULT_ADMIN_ROLE`, and what a bytes32-valued map
/// yields for a key it does not hold.
pub const ZERO_BYTES32: &str = "0x0000000000000000000000000000000000000000000000000000000000000000";

/// How a value type behaves: numeric values add and subtract, the others
/// are assigned and cleared.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LeafClass {
    /// `uint*`, and an untyped state (go-pflow's default).
    Unsigned,
    /// `int*`.
    Signed,
    /// `address`: a `"0x…"` string, 40 hex digits.
    Address,
    /// `bytes32`: a `"0x…"` string, 64 hex digits (a role id).
    Bytes32,
    Bool,
    String,
    /// A struct the schema declares in [`Schema::types`].
    Struct,
    /// Anything else: no known zero value.
    Opaque,
}

impl LeafClass {
    pub fn is_numeric(self) -> bool {
        matches!(self, LeafClass::Unsigned | LeafClass::Signed)
    }
}

/// A parsed state type: a scalar, or `map[key]elem`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ValueType {
    Scalar(String),
    Map { key: String, elem: Box<ValueType> },
}

impl ValueType {
    /// Reads a type string. One that is not a well-formed map type is a
    /// scalar named by the whole string.
    pub fn parse(s: &str) -> ValueType {
        let s = s.trim();
        if let Some(rest) = s.strip_prefix("map[") {
            if let Some(end) = rest.find(']') {
                if end > 0 && end + 1 < rest.len() {
                    return ValueType::Map {
                        key: rest[..end].to_string(),
                        elem: Box::new(ValueType::parse(&rest[end + 1..])),
                    };
                }
            }
        }
        ValueType::Scalar(s.to_string())
    }

    pub fn is_map(&self) -> bool {
        matches!(self, ValueType::Map { .. })
    }

    /// The number of map levels.
    pub fn depth(&self) -> usize {
        match self {
            ValueType::Map { elem, .. } => 1 + elem.depth(),
            ValueType::Scalar(_) => 0,
        }
    }

    /// The innermost element type's name.
    pub fn leaf(&self) -> &str {
        match self {
            ValueType::Map { elem, .. } => elem.leaf(),
            ValueType::Scalar(n) => n,
        }
    }

    /// The zero value in the marking's representation; `None` for an
    /// opaque type. A struct's zero is the empty object: canonical form
    /// drops zero fields, and a read of a missing field yields its zero.
    pub fn zero_value(&self, schema: &Schema) -> Option<Value> {
        match self {
            ValueType::Map { .. } => Some(Value::Object(Map::new())),
            ValueType::Scalar(n) => scalar_zero(schema, n),
        }
    }
}

impl std::fmt::Display for ValueType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ValueType::Map { key, elem } => write!(f, "map[{key}]{elem}"),
            ValueType::Scalar(n) => f.write_str(n),
        }
    }
}

fn scalar_zero(schema: &Schema, name: &str) -> Option<Value> {
    Some(match class_of(schema, name) {
        LeafClass::Unsigned | LeafClass::Signed => Value::from(0i64),
        LeafClass::Address => Value::from(ZERO_ADDRESS),
        LeafClass::Bytes32 => Value::from(ZERO_BYTES32),
        LeafClass::Bool => Value::Bool(false),
        LeafClass::String => Value::from(""),
        LeafClass::Struct => Value::Object(Map::new()),
        LeafClass::Opaque => return None,
    })
}

/// The zero value of a scalar type with every struct field spelled out
/// (a struct's fields in declaration order): what a guard reads for a
/// missing key, and what pflow-cel writes as the CEL zero literal.
pub fn full_zero(schema: &Schema, t: &ValueType) -> Option<Value> {
    match t {
        ValueType::Map { .. } => Some(Value::Object(Map::new())),
        ValueType::Scalar(n) => match schema.struct_type(n) {
            Some(st) => {
                let mut m = Map::new();
                for f in &st.fields {
                    m.insert(
                        f.name.clone(),
                        full_zero(schema, &ValueType::parse(&f.typ))?,
                    );
                }
                Some(Value::Object(m))
            }
            None => scalar_zero(schema, n),
        },
    }
}

/// The behaviour class of a scalar type name.
pub fn class_of(schema: &Schema, name: &str) -> LeafClass {
    if name.is_empty() || name.starts_with("uint") {
        LeafClass::Unsigned
    } else if name.starts_with("int") {
        LeafClass::Signed
    } else {
        match name {
            "address" => LeafClass::Address,
            "bytes32" => LeafClass::Bytes32,
            "bool" => LeafClass::Bool,
            "string" => LeafClass::String,
            _ if schema.struct_type(name).is_some() => LeafClass::Struct,
            _ => LeafClass::Opaque,
        }
    }
}

/// Whether a map's keys are integers (`uint*`/`int*`) rather than strings.
pub fn int_keyed(key: &str) -> bool {
    key.starts_with("uint") || key.starts_with("int")
}

/// A canonical decimal integer key (`"0"`, `"7"`, `"-3"`; not `"07"`,
/// `"+7"` or `""`).
pub fn parse_int_key(k: &str) -> Option<i64> {
    let n: i64 = k.parse().ok()?;
    (n.to_string() == k).then_some(n)
}

/// The parsed type of a state; a token place is an unsigned scalar.
pub fn state_type(st: &State) -> ValueType {
    if st.is_token() {
        ValueType::Scalar("uint".into())
    } else {
        ValueType::parse(&st.typ)
    }
}

/// Refuses anything that is not a JSON value over `i64` integers: a
/// fraction, a float, an integer outside `i64`.
pub fn check_integers(v: &Value) -> Result<(), String> {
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

/// Whether `v` is a zero value: 0, false, "", the zero address, the zero
/// bytes32, null, or an object all of whose entries are zero. One rule for
/// every type, so canonical forms agree across implementations.
pub fn is_zero(v: &Value) -> bool {
    match v {
        Value::Null => true,
        Value::Number(n) => n.as_i64() == Some(0),
        Value::Bool(b) => !b,
        Value::String(s) => s.is_empty() || s == ZERO_ADDRESS || s == ZERO_BYTES32,
        Value::Object(m) => m.values().all(is_zero),
        Value::Array(_) => false,
    }
}

/// Drops zero entries from objects, recursively.
pub fn canonical_value(v: &Value) -> Value {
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

/// Checks a value against a type: integers in range, addresses and bytes32
/// as strings, struct fields declared and of their types, integer map keys
/// in canonical decimal. `null` is any type's zero.
pub fn check_value(schema: &Schema, t: &ValueType, v: &Value) -> Result<(), String> {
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
                check_value(schema, elem, e).map_err(|err| format!("[{k}]: {err}"))?;
            }
            Ok(())
        }
        ValueType::Scalar(name) => match class_of(schema, name) {
            LeafClass::Unsigned => match v.as_i64() {
                Some(n) if n >= 0 => Ok(()),
                Some(_) => Err("want a non-negative integer".into()),
                None => Err("want an integer".into()),
            },
            LeafClass::Signed => v
                .as_i64()
                .map(|_| ())
                .ok_or_else(|| "want an integer".into()),
            LeafClass::Address | LeafClass::Bytes32 | LeafClass::String => {
                v.as_str().map(|_| ()).ok_or_else(|| "want a string".into())
            }
            LeafClass::Bool => v.as_bool().map(|_| ()).ok_or_else(|| "want a bool".into()),
            LeafClass::Struct => {
                let st = schema.struct_type(name).expect("class Struct");
                let obj = v
                    .as_object()
                    .ok_or_else(|| format!("want an object for struct {name}"))?;
                for (k, e) in obj {
                    let f = st
                        .fields
                        .iter()
                        .find(|f| &f.name == k)
                        .ok_or_else(|| format!("struct {name} has no field {k}"))?;
                    check_value(schema, &ValueType::parse(&f.typ), e)
                        .map_err(|err| format!(".{k}: {err}"))?;
                }
                Ok(())
            }
            LeafClass::Opaque => Ok(()),
        },
    }
}
