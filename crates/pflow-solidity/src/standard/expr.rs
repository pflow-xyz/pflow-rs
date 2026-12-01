//! Guard expressions to Solidity, with the guard's own semantics.
//!
//! A guard means what `pflow_tokenmodel::firing` (and pflow-cel) say it
//! means: integers are `int64`, arithmetic that leaves `int64` or divides
//! by zero is an *error* rather than a value, and `&&` / `||` are
//! commutative over errors (`false && error` is `false`, `error || true`
//! is `true`). Solidity's checked `uint256` arithmetic would answer a
//! different question (a revert where the net says `false`, a value where
//! the net says "error"), so a guard is not printed as a Solidity boolean.
//! It is compiled to three-valued logic over `int256`:
//!
//! - an integer expression is an `int256` that is either a value within
//!   `int64` or the sentinel `_ERR` (`type(int256).min`); `_add`, `_sub`,
//!   `_mul`, `_div`, `_mod`, `_neg` propagate `_ERR` and return it on
//!   overflow or a zero divisor;
//! - a condition is a `uint8`: 0 false, 1 true, 2 error; `_and`, `_or`,
//!   `_not`, and the comparisons `_lti`, `_eqi`, ... produce it.
//!
//! Nothing in a compiled guard reverts or has a side effect, so evaluating
//! both operands of `&&` eagerly is the same as CEL's commutative rule.

use std::collections::BTreeMap;

use pflow_tokenmodel::firing::value::{class_of, LeafClass, ValueType};
use pflow_tokenmodel::guard::Node;
use pflow_tokenmodel::Schema;

/// A Solidity type the emitter uses.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Sol {
    /// `uint256`: an unsigned place or parameter (values within `int64`).
    Uint,
    /// `int256`: a signed place or parameter (values within `int64`).
    Int,
    Address,
    Bytes32,
    Bool,
    /// `string`.
    Str,
    /// `bytes`: data passed through to a callback or a verifier.
    Bytes,
    /// `uint8`: an ECDSA `v`.
    U8,
    /// A struct the schema declares.
    Struct(String),
    /// `T[]`.
    Array(Box<Sol>),
    /// `mapping(K => V)`.
    Map(Box<Sol>, Box<Sol>),
}

impl Sol {
    /// The Solidity type of a schema scalar type name.
    pub fn of_scalar(schema: &Schema, name: &str) -> Result<Sol, String> {
        Ok(match class_of(schema, name) {
            LeafClass::Unsigned => Sol::Uint,
            LeafClass::Signed => Sol::Int,
            LeafClass::Address => Sol::Address,
            LeafClass::Bytes32 => Sol::Bytes32,
            LeafClass::Bool => Sol::Bool,
            LeafClass::String => Sol::Str,
            LeafClass::Struct => Sol::Struct(name.to_string()),
            LeafClass::Opaque => {
                return Err(format!(
                    "type {name:?} has no Solidity form (not a scalar, and no struct declares it)"
                ))
            }
        })
    }

    /// The Solidity type of a parsed schema type.
    pub fn of(schema: &Schema, t: &ValueType) -> Result<Sol, String> {
        match t {
            ValueType::Scalar(n) => Sol::of_scalar(schema, n),
            ValueType::Map { key, elem } => {
                let k = Sol::of_scalar(schema, key)?;
                if matches!(k, Sol::Struct(_)) {
                    return Err(format!("a struct ({key}) cannot be a mapping key"));
                }
                Ok(Sol::Map(Box::new(k), Box::new(Sol::of(schema, elem)?)))
            }
        }
    }

    /// The type in a declaration (`mapping(address => uint256)`).
    pub fn decl(&self) -> String {
        match self {
            Sol::Uint => "uint256".into(),
            Sol::Int => "int256".into(),
            Sol::Address => "address".into(),
            Sol::Bytes32 => "bytes32".into(),
            Sol::Bool => "bool".into(),
            Sol::Str => "string".into(),
            Sol::Bytes => "bytes".into(),
            Sol::U8 => "uint8".into(),
            Sol::Struct(n) => n.clone(),
            Sol::Array(e) => format!("{}[]", e.decl()),
            Sol::Map(k, v) => format!("mapping({} => {})", k.decl(), v.decl()),
        }
    }

    /// The ABI type (`uint256[]`, `(uint256,uint256,...)` for a struct).
    pub fn abi(&self, schema: &Schema) -> String {
        match self {
            Sol::Struct(n) => {
                let fields: Vec<String> = schema
                    .struct_type(n)
                    .map(|st| {
                        st.fields
                            .iter()
                            .map(|f| {
                                Sol::of_scalar(schema, &f.typ)
                                    .map(|s| s.abi(schema))
                                    .unwrap_or_default()
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                format!("({})", fields.join(","))
            }
            Sol::Array(e) => format!("{}[]", e.abi(schema)),
            other => other.decl(),
        }
    }

    /// Whether a value of this type needs a data location as a parameter.
    pub fn is_reference(&self) -> bool {
        matches!(
            self,
            Sol::Str | Sol::Bytes | Sol::Struct(_) | Sol::Array(_)
        )
    }

    /// The type as an external function parameter.
    pub fn param(&self) -> String {
        if self.is_reference() {
            format!("{} calldata", self.decl())
        } else {
            self.decl()
        }
    }

    /// The type as a memory local or return value.
    pub fn local(&self) -> String {
        if self.is_reference() {
            format!("{} memory", self.decl())
        } else {
            self.decl()
        }
    }

    pub fn is_numeric(&self) -> bool {
        matches!(self, Sol::Uint | Sol::Int | Sol::U8)
    }
}

/// A compiled expression.
#[derive(Debug, Clone, PartialEq)]
pub enum E {
    /// An `int256` that may be `_ERR`.
    I(String),
    /// A three-valued condition (`uint8`: 0, 1, 2 = error).
    T(String),
    /// A value of a type that cannot be an error (a storage read, a
    /// parameter, an address).
    V(String, Sol),
    /// A string literal whose type the other operand decides (an address,
    /// a bytes32 role id, a string).
    S(String),
}

/// A variable the guard can name: its Solidity expression and type.
#[derive(Debug, Clone, PartialEq)]
pub struct Var {
    pub expr: String,
    pub ty: Sol,
}

/// The storage variable of a place.
pub fn storage(place: &str) -> String {
    format!("_{place}")
}

/// Solidity's reserved words (and the deprecated `now`), which a
/// parameter or local may not be named.
const RESERVED: &[&str] = &[
    "now", "var", "after", "alias", "apply", "auto", "byte", "case", "copyof", "default", "define",
    "final", "implements", "in", "inline", "let", "macro", "match", "mutable", "null", "of",
    "partial", "promise", "reference", "relocatable", "sealed", "sizeof", "static", "supports",
    "switch", "typedef", "typeof", "unchecked", "address", "bool", "string", "bytes", "mapping",
    "struct", "event", "error", "function", "contract", "return", "returns", "emit", "delete",
    "new", "this", "super", "msg", "block", "tx", "abi", "type", "assembly", "constant", "storage",
    "memory", "calldata", "public", "private", "internal", "external", "pure", "view", "payable",
    "virtual", "override", "modifier", "constructor", "fallback", "receive", "library",
    "interface", "enum", "if", "else", "for", "while", "do", "break", "continue", "try", "catch",
    "revert", "require", "assert", "import", "pragma", "using", "is", "true", "false", "wei",
    "gwei", "ether", "seconds", "minutes", "hours", "days", "weeks", "years", "immutable",
    "indexed", "anonymous", "selfdestruct", "uint", "int",
];

/// A Solidity identifier for a net name: the name itself, or with `_`
/// appended when Solidity reserves it (`now` -> `now_`).
pub fn ident(name: &str) -> String {
    if RESERVED.contains(&name)
        || name.starts_with("uint")
        || name.starts_with("int")
        || name.starts_with("bytes")
    {
        format!("{name}_")
    } else {
        name.to_string()
    }
}

/// `0x` + 40 lowercase hex digits.
pub fn is_address_text(s: &str) -> bool {
    s.len() == 42 && s.starts_with("0x") && s[2..].bytes().all(|b| b.is_ascii_hexdigit())
}

/// `0x` + 64 hex digits.
pub fn is_bytes32_text(s: &str) -> bool {
    s.len() == 66 && s.starts_with("0x") && s[2..].bytes().all(|b| b.is_ascii_hexdigit())
}

/// An address literal that needs no checksum.
pub fn address_lit(s: &str) -> String {
    format!("address(bytes20(hex\"{}\"))", s[2..].to_ascii_lowercase())
}

/// A bytes32 literal.
pub fn bytes32_lit(s: &str) -> String {
    format!("bytes32(hex\"{}\")", s[2..].to_ascii_lowercase())
}

/// A string literal, escaped.
pub fn string_lit(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 || (c as u32) >= 0x7f => {
                out.push_str(&format!("\\u{:04x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// What a guard can read: the schema's places (as storage) and the
/// transaction's variables.
pub struct Cx<'a> {
    pub schema: &'a Schema,
    pub vars: &'a BTreeMap<String, Var>,
}

fn err<T>(s: impl Into<String>) -> Result<T, String> {
    Err(s.into())
}

impl Cx<'_> {
    /// The type a place's storage has.
    pub fn place_type(&self, id: &str) -> Result<Sol, String> {
        let st = self
            .schema
            .state_by_id(id)
            .ok_or_else(|| format!("no place {id}"))?;
        if st.is_token() {
            return Ok(Sol::Uint);
        }
        Sol::of(self.schema, &ValueType::parse(&st.typ))
    }

    pub fn compile(&self, n: &Node) -> Result<E, String> {
        Ok(match n {
            Node::Number(v) => E::I(format!("int256({v})")),
            Node::Float(f) => return err(format!("float literal {f}")),
            Node::Bool(b) => E::T(if *b { "1" } else { "0" }.into()),
            Node::Str(s) => E::S(s.clone()),
            Node::Identifier(name) if name == "caller" => E::V("msg.sender".into(), Sol::Address),
            Node::Identifier(name) => {
                if let Some(v) = self.vars.get(name) {
                    value(v.expr.clone(), v.ty.clone())
                } else if self.schema.state_by_id(name).is_some() {
                    value(storage(name), self.place_type(name)?)
                } else {
                    return err(format!("undeclared reference to '{name}'"));
                }
            }
            Node::Index { object, index } => {
                let (obj, ty) = match self.compile(object)? {
                    E::V(o, t @ Sol::Map(..)) => (o, t),
                    other => return err(format!("cannot index {other:?}")),
                };
                let Sol::Map(k, v) = ty else { unreachable!() };
                let key = self.convert(self.compile(index)?, &k, true)?;
                value(format!("{obj}[{key}]"), *v)
            }
            Node::Field { object, field } => match self.compile(object)? {
                E::V(o, Sol::Struct(sname)) => {
                    let st = self
                        .schema
                        .struct_type(&sname)
                        .ok_or_else(|| format!("no struct {sname}"))?;
                    let f = st
                        .fields
                        .iter()
                        .find(|f| &f.name == field)
                        .ok_or_else(|| format!("struct {sname} has no field {field}"))?;
                    value(format!("{o}.{field}"), Sol::of_scalar(self.schema, &f.typ)?)
                }
                other => return err(format!("cannot read .{field} of {other:?}")),
            },
            Node::Call { func, args } => match (func.as_str(), args.as_slice()) {
                ("address", [Node::Number(v)]) if *v >= 0 => {
                    E::V(format!("address(uint160({v}))"), Sol::Address)
                }
                ("len", [a]) => match self.compile(a)? {
                    E::V(x, Sol::Array(_)) => E::I(format!("int256({x}.length)")),
                    E::V(x, Sol::Str) => E::I(format!("int256(bytes({x}).length)")),
                    E::S(s) => E::I(format!("int256({})", s.chars().count())),
                    other => return err(format!("len() of {other:?} (a mapping has no size on chain)")),
                },
                _ => return err(format!("function {func}()")),
            },
            Node::Unary { op, operand } => match op.as_str() {
                "!" => E::T(format!("_not({})", self.tri_of(self.compile(operand)?)?)),
                "-" => E::I(format!("_neg({})", self.int_of(self.compile(operand)?)?)),
                _ => return err(format!("operator {op}")),
            },
            Node::Binary { op, left, right } => {
                let l = self.compile(left)?;
                let r = self.compile(right)?;
                match op.as_str() {
                    "&&" => E::T(format!("_and({}, {})", self.tri_of(l)?, self.tri_of(r)?)),
                    "||" => E::T(format!("_or({}, {})", self.tri_of(l)?, self.tri_of(r)?)),
                    "+" | "-" | "*" | "/" | "%" => {
                        let f = match op.as_str() {
                            "+" => "_add",
                            "-" => "_sub",
                            "*" => "_mul",
                            "/" => "_div",
                            _ => "_mod",
                        };
                        E::I(format!("{f}({}, {})", self.int_of(l)?, self.int_of(r)?))
                    }
                    "<" | "<=" | ">" | ">=" => {
                        let f = match op.as_str() {
                            "<" => "_lti",
                            "<=" => "_lei",
                            ">" => "_gti",
                            _ => "_gei",
                        };
                        E::T(format!("{f}({}, {})", self.int_of(l)?, self.int_of(r)?))
                    }
                    "==" | "!=" => {
                        let eq = self.equality(l, r)?;
                        if op == "==" {
                            E::T(eq)
                        } else {
                            E::T(format!("_not({eq})"))
                        }
                    }
                    _ => return err(format!("operator {op}")),
                }
            }
        })
    }

    fn equality(&self, l: E, r: E) -> Result<String, String> {
        let numeric = |e: &E| matches!(e, E::I(_)) || matches!(e, E::V(_, t) if t.is_numeric());
        let boolish = |e: &E| matches!(e, E::T(_)) || matches!(e, E::V(_, Sol::Bool));
        if numeric(&l) && numeric(&r) {
            return Ok(format!("_eqi({}, {})", self.int_of(l)?, self.int_of(r)?));
        }
        if boolish(&l) && boolish(&r) {
            return Ok(format!("_eqt({}, {})", self.tri_of(l)?, self.tri_of(r)?));
        }
        let (l, r) = match (&l, &r) {
            (E::S(_), E::V(..)) => (r, l),
            _ => (l, r),
        };
        match (&l, &r) {
            (E::V(a, Sol::Str), E::V(b, Sol::Str)) => Ok(format!(
                "_tb(keccak256(bytes({a})) == keccak256(bytes({b})))"
            )),
            (E::V(a, Sol::Str), E::S(s)) => Ok(format!(
                "_tb(keccak256(bytes({a})) == keccak256(bytes({})))",
                string_lit(s)
            )),
            (E::V(a, t), E::S(_)) => Ok(format!("_tb({a} == {})", self.convert(r.clone(), t, false)?)),
            (E::V(a, ta), E::V(b, tb)) if ta == tb && !matches!(ta, Sol::Struct(_) | Sol::Array(_) | Sol::Map(..) | Sol::Bytes) => {
                Ok(format!("_tb({a} == {b})"))
            }
            (E::S(a), E::S(b)) => Ok(if a == b { "1" } else { "0" }.into()),
            _ => err(format!("== between {l:?} and {r:?}")),
        }
    }

    /// The `int256` form of an integer expression.
    pub fn int_of(&self, e: E) -> Result<String, String> {
        match e {
            E::I(x) => Ok(x),
            E::V(x, Sol::Uint) | E::V(x, Sol::U8) => Ok(format!("int256(uint256({x}))")),
            E::V(x, Sol::Int) => Ok(x),
            other => err(format!("not an integer: {other:?}")),
        }
    }

    /// The three-valued form of a condition.
    pub fn tri_of(&self, e: E) -> Result<String, String> {
        match e {
            E::T(x) => Ok(x),
            E::V(x, Sol::Bool) => Ok(format!("_tb({x})")),
            other => err(format!("not a condition: {other:?}")),
        }
    }

    /// `e` as a value of type `t`: a map key, an arc's value, an event
    /// argument. An integer becomes the unsigned or signed value (a key may
    /// wrap: a negative key reads a slot no marking holds, so its zero).
    pub fn convert(&self, e: E, t: &Sol, key: bool) -> Result<String, String> {
        match (t, e) {
            (Sol::Uint, e @ (E::I(_) | E::V(_, Sol::Uint | Sol::Int | Sol::U8))) => {
                let i = self.int_of(e)?;
                Ok(if key { format!("uint256({i})") } else { format!("_u({i})") })
            }
            (Sol::U8, e @ (E::I(_) | E::V(..))) => Ok(format!("uint8(_u({}))", self.int_of(e)?)),
            (Sol::Int, e @ (E::I(_) | E::V(_, Sol::Uint | Sol::Int | Sol::U8))) => {
                let i = self.int_of(e)?;
                Ok(if key { i } else { format!("_s({i})") })
            }
            (Sol::Bool, E::T(x)) => Ok(format!("({x} == 1)")),
            (Sol::Bool, E::V(x, Sol::Bool)) => Ok(x),
            (Sol::Address, E::S(s)) if is_address_text(&s) => Ok(address_lit(&s)),
            (Sol::Bytes32, E::S(s)) if is_bytes32_text(&s) => Ok(bytes32_lit(&s)),
            (Sol::Str, E::S(s)) => Ok(string_lit(&s)),
            (t, E::V(x, vt)) if &vt == t => Ok(x),
            (t, e) => err(format!("cannot use {e:?} as {}", t.decl())),
        }
    }
}

fn value(expr: String, ty: Sol) -> E {
    E::V(expr, ty)
}

/// The helper functions compiled guards call: `int64` arithmetic with an
/// error sentinel and three-valued logic, as in CEL.
pub const HELPERS: &str = r#"    // ============ Guard semantics (int64, errors, CEL's && and ||) ============

    int256 internal constant _ERR = type(int256).min;
    int256 internal constant _I64_MAX = 9223372036854775807;
    int256 internal constant _I64_MIN = -9223372036854775808;

    function _ck(int256 v) internal pure returns (int256) {
        return (v > _I64_MAX || v < _I64_MIN) ? _ERR : v;
    }
    function _add(int256 a, int256 b) internal pure returns (int256) {
        return (a == _ERR || b == _ERR) ? _ERR : _ck(a + b);
    }
    function _sub(int256 a, int256 b) internal pure returns (int256) {
        return (a == _ERR || b == _ERR) ? _ERR : _ck(a - b);
    }
    function _mul(int256 a, int256 b) internal pure returns (int256) {
        return (a == _ERR || b == _ERR) ? _ERR : _ck(a * b);
    }
    function _div(int256 a, int256 b) internal pure returns (int256) {
        return (a == _ERR || b == _ERR || b == 0) ? _ERR : _ck(a / b);
    }
    function _mod(int256 a, int256 b) internal pure returns (int256) {
        return (a == _ERR || b == _ERR || b == 0) ? _ERR : _ck(a % b);
    }
    function _neg(int256 a) internal pure returns (int256) {
        return a == _ERR ? _ERR : _ck(-a);
    }
    function _tb(bool b) internal pure returns (uint8) {
        return b ? 1 : 0;
    }
    function _not(uint8 a) internal pure returns (uint8) {
        return a == 2 ? 2 : 1 - a;
    }
    function _and(uint8 a, uint8 b) internal pure returns (uint8) {
        if (a == 0 || b == 0) return 0;
        return (a == 2 || b == 2) ? 2 : 1;
    }
    function _or(uint8 a, uint8 b) internal pure returns (uint8) {
        if (a == 1 || b == 1) return 1;
        return (a == 2 || b == 2) ? 2 : 0;
    }
    function _eqt(uint8 a, uint8 b) internal pure returns (uint8) {
        return (a == 2 || b == 2) ? 2 : (a == b ? 1 : 0);
    }
    function _eqi(int256 a, int256 b) internal pure returns (uint8) {
        return (a == _ERR || b == _ERR) ? 2 : (a == b ? 1 : 0);
    }
    function _lti(int256 a, int256 b) internal pure returns (uint8) {
        return (a == _ERR || b == _ERR) ? 2 : (a < b ? 1 : 0);
    }
    function _lei(int256 a, int256 b) internal pure returns (uint8) {
        return (a == _ERR || b == _ERR) ? 2 : (a <= b ? 1 : 0);
    }
    function _gti(int256 a, int256 b) internal pure returns (uint8) {
        return (a == _ERR || b == _ERR) ? 2 : (a > b ? 1 : 0);
    }
    function _gei(int256 a, int256 b) internal pure returns (uint8) {
        return (a == _ERR || b == _ERR) ? 2 : (a >= b ? 1 : 0);
    }
    /// An integer the net produced, as an unsigned value: only reached after
    /// the guard holds, so it is in range.
    function _u(int256 a) internal pure returns (uint256) {
        if (a < 0) revert PflowGuardError();
        return uint256(a);
    }
    function _s(int256 a) internal pure returns (int256) {
        if (a == _ERR) revert PflowGuardError();
        return a;
    }
"#;
