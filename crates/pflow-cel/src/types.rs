//! State value types: go-pflow's type strings (`uint256`,
//! `map[address]map[address]uint256`), parsed, and their zero values.

use serde_json::Value;

/// The zero value of an address: what `address(0)` translates to and what
/// an address-valued map yields for a key it does not hold.
pub const ZERO_ADDRESS: &str = "0x0000000000000000000000000000000000000000";

/// How a value type behaves: numeric values add and subtract, the others
/// are assigned.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LeafClass {
    /// `uint*`, and an untyped state (go-pflow's default).
    Unsigned,
    /// `int*`.
    Signed,
    /// `address`: a `"0x..."` string.
    Address,
    Bool,
    String,
    /// Anything else (a struct such as `VestingSchedule`).
    Opaque,
}

/// A parsed state type: a scalar, or `map[key]elem`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ValueType {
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

    /// The CEL text of the type's zero value; `None` for a type whose zero
    /// value is not known (an opaque struct).
    pub fn zero_cel(&self) -> Option<String> {
        match self {
            ValueType::Map { .. } => Some("{}".into()),
            ValueType::Scalar(n) => match class_of(n) {
                LeafClass::Unsigned | LeafClass::Signed => Some("0".into()),
                LeafClass::Address => Some(format!("\"{ZERO_ADDRESS}\"")),
                LeafClass::Bool => Some("false".into()),
                LeafClass::String => Some("\"\"".into()),
                LeafClass::Opaque => None,
            },
        }
    }

    /// The zero value in the marking's representation; `None` for an
    /// opaque type (absent).
    pub fn zero_value(&self) -> Option<Value> {
        match self {
            ValueType::Map { .. } => Some(Value::Object(Default::default())),
            ValueType::Scalar(n) => match class_of(n) {
                LeafClass::Unsigned | LeafClass::Signed => Some(Value::from(0i64)),
                LeafClass::Address => Some(Value::from(ZERO_ADDRESS)),
                LeafClass::Bool => Some(Value::Bool(false)),
                LeafClass::String => Some(Value::from("")),
                LeafClass::Opaque => None,
            },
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

pub(crate) fn class_of(name: &str) -> LeafClass {
    if name.is_empty() || name.starts_with("uint") {
        LeafClass::Unsigned
    } else if name.starts_with("int") {
        LeafClass::Signed
    } else {
        match name {
            "address" => LeafClass::Address,
            "bool" => LeafClass::Bool,
            "string" => LeafClass::String,
            _ => LeafClass::Opaque,
        }
    }
}

/// Whether a map's keys are integers (`uint*`/`int*`) rather than strings.
pub(crate) fn int_keyed(key: &str) -> bool {
    key.starts_with("uint") || key.starts_with("int")
}

/// A canonical decimal integer key (`"0"`, `"7"`, `"-3"`; not `"07"`,
/// `"+7"` or `""`).
pub(crate) fn parse_int_key(k: &str) -> Option<i64> {
    let n: i64 = k.parse().ok()?;
    (n.to_string() == k).then_some(n)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_nested_maps() {
        let t = ValueType::parse("map[uint256]map[address]uint256");
        assert_eq!(t.depth(), 2);
        assert_eq!(t.leaf(), "uint256");
        assert_eq!(t.to_string(), "map[uint256]map[address]uint256");
        assert_eq!(
            ValueType::parse("map[]x"),
            ValueType::Scalar("map[]x".into())
        );
        assert_eq!(parse_int_key("07"), None);
        assert_eq!(parse_int_key("-3"), Some(-3));
    }
}
