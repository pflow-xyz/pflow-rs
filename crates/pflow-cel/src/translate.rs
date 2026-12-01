//! Guard AST to CEL source.

use pflow_tokenmodel::acl;
use pflow_tokenmodel::firing::value::{class_of, state_type, LeafClass, ValueType, ZERO_ADDRESS, ZERO_BYTES32};
use pflow_tokenmodel::guard::Node;
use pflow_tokenmodel::Schema;

/// A guard that has no CEL form: a float literal, a function CEL does not
/// have, an identifier CEL reserves.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TranslateError {
    pub reason: String,
}

impl std::fmt::Display for TranslateError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "guard has no CEL form: {}", self.reason)
    }
}

impl std::error::Error for TranslateError {}

fn untranslatable(reason: impl Into<String>) -> TranslateError {
    TranslateError {
        reason: reason.into(),
    }
}

/// The words CEL's grammar keeps, which an identifier or a field name may
/// not be.
const CEL_RESERVED: &[&str] = &[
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

const CEL_BINARY: &[&str] = &[
    "&&", "||", "==", "!=", "<", "<=", ">", ">=", "+", "-", "*", "/", "%",
];

/// Writes a guard AST (pflow-tokenmodel's `guard::Node`, go-pflow's
/// `tokenmodel/guard` AST, the one the contract backends translate) as CEL
/// source. The schema says which identifiers are maps and what their values
/// are, so that a read of a key a map does not hold yields the value type's
/// zero, as contract storage does, instead of CEL's "no such key" error:
///
/// ```text
/// balances[from]  ->  (from in balances ? balances[from] : 0)
/// ```
///
/// The text is the same, byte for byte, as go-pflow's `cel.GuardToCEL`
/// writes for the same AST: every operation fully parenthesized, one space
/// around binary operators, strings double-quoted.
pub fn guard_to_cel(node: &Node, schema: &Schema) -> Result<String, TranslateError> {
    let mut out = String::new();
    emit(&mut out, node, schema)?;
    Ok(out)
}

/// An action's guard, desugared ([`acl::action_guard`]: `hasRole`,
/// `getRoleAdmin`, role names) and translated: `Ok(None)` when it has none.
pub fn action_guard_cel(
    schema: &Schema,
    action_id: &str,
) -> Result<Option<String>, TranslateError> {
    let action = schema
        .action_by_id(action_id)
        .ok_or_else(|| untranslatable(format!("no action {action_id:?}")))?;
    match acl::action_guard(schema, action) {
        Ok(None) => Ok(None),
        Ok(Some(node)) => guard_to_cel(&node, schema).map(Some),
        Err(e) => Err(untranslatable(e.to_string())),
    }
}

/// One guard clause (a top-level `&&` conjunct of an action's guard, as
/// `guard::Node::conjuncts` cuts it), desugared ([`acl::desugar`]:
/// `hasRole`, `getRoleAdmin`, role names) and translated. The desugaring
/// rewrites node by node, so the clauses' CEL, joined left to right with
/// `&&`, is [`action_guard_cel`]'s text for the whole guard.
pub fn clause_cel(clause: &Node, schema: &Schema) -> Result<String, TranslateError> {
    let node = acl::desugar(clause, schema).map_err(|e| untranslatable(e.to_string()))?;
    guard_to_cel(&node, schema)
}

/// An action's access modifier as the CEL conjunct it desugars to
/// ([`acl::access_guard`]): `Ok(None)` when anyone may fire it.
pub fn action_access_cel(
    schema: &Schema,
    action_id: &str,
) -> Result<Option<String>, TranslateError> {
    let action = schema
        .action_by_id(action_id)
        .ok_or_else(|| untranslatable(format!("no action {action_id:?}")))?;
    match acl::access_guard(schema, action) {
        Ok(None) => Ok(None),
        Ok(Some(node)) => guard_to_cel(&node, schema).map(Some),
        Err(e) => Err(untranslatable(e.to_string())),
    }
}

fn emit(out: &mut String, node: &Node, schema: &Schema) -> Result<(), TranslateError> {
    match node {
        Node::Binary { op, left, right } => {
            if !CEL_BINARY.contains(&op.as_str()) {
                return Err(untranslatable(format!("operator {op:?}")));
            }
            out.push('(');
            emit(out, left, schema)?;
            out.push(' ');
            out.push_str(op);
            out.push(' ');
            emit(out, right, schema)?;
            out.push(')');
        }
        Node::Unary { op, operand } => {
            if op != "!" && op != "-" {
                return Err(untranslatable(format!("operator {op:?}")));
            }
            out.push('(');
            out.push_str(op);
            emit(out, operand, schema)?;
            out.push(')');
        }
        Node::Index { object, index } => {
            let obj = guard_to_cel(object, schema)?;
            let key = guard_to_cel(index, schema)?;
            if let Some(ValueType::Map { elem, .. }) = type_of(object, schema) {
                if let Some(zero) = zero_cel(schema, &elem) {
                    out.push_str(&format!("({key} in {obj} ? {obj}[{key}] : {zero})"));
                    return Ok(());
                }
            }
            out.push_str(&format!("{obj}[{key}]"));
        }
        Node::Field { object, field } => {
            check_name(field, "field")?;
            emit(out, object, schema)?;
            out.push('.');
            out.push_str(field);
        }
        Node::Call { func, args } => emit_call(out, func, args, schema)?,
        Node::Identifier(name) => {
            check_name(name, "identifier")?;
            out.push_str(name);
        }
        Node::Number(n) => out.push_str(&n.to_string()),
        Node::Float(f) => {
            return Err(untranslatable(format!(
                "float literal {f} (guards compute in integers)"
            )))
        }
        Node::Str(s) => out.push_str(&quote(s)?),
        Node::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
    }
    Ok(())
}

fn emit_call(
    out: &mut String,
    func: &str,
    args: &[Node],
    schema: &Schema,
) -> Result<(), TranslateError> {
    match func {
        "address" => match args {
            [Node::Number(n)] if *n >= 0 => {
                out.push_str(&format!("\"0x{n:040x}\""));
                Ok(())
            }
            _ => Err(untranslatable(
                "address() takes one non-negative integer literal",
            )),
        },
        "len" => match args {
            [arg] => {
                out.push_str("size(");
                emit(out, arg, schema)?;
                out.push(')');
                Ok(())
            }
            _ => Err(untranslatable("len() takes one argument")),
        },
        _ => Err(untranslatable(format!(
            "function {func}() (CEL has no such function; a validator cannot call contract code)"
        ))),
    }
}

fn check_name(name: &str, what: &str) -> Result<(), TranslateError> {
    if CEL_RESERVED.contains(&name) {
        return Err(untranslatable(format!(
            "{what} {name:?} is a CEL reserved word"
        )));
    }
    Ok(())
}

/// A CEL double-quoted string literal. Control characters have no portable
/// escape in both CEL parsers, so they are refused.
fn quote(v: &str) -> Result<String, TranslateError> {
    let mut out = String::from("\"");
    for c in v.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 || c as u32 == 0x7f => {
                return Err(untranslatable(format!(
                    "control character U+{:04X} in a string literal",
                    c as u32
                )))
            }
            c => out.push(c),
        }
    }
    out.push('"');
    Ok(out)
}

/// The value type of an expression when the schema says it: a data state
/// named by an identifier, an index into one, or a field of a struct.
fn type_of(node: &Node, schema: &Schema) -> Option<ValueType> {
    match node {
        Node::Identifier(name) => schema.state_by_id(name).map(state_type),
        Node::Index { object, .. } => match type_of(object, schema)? {
            ValueType::Map { elem, .. } => Some(*elem),
            ValueType::Scalar(_) => None,
        },
        Node::Field { object, field } => match type_of(object, schema)? {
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

/// The CEL text of a type's zero value; `None` for a type whose zero is not
/// known (an undeclared struct). A declared struct's zero is a map literal
/// of every field at its zero, in declaration order:
/// `{"total": 0, "revocable": false}`.
pub(crate) fn zero_cel(schema: &Schema, t: &ValueType) -> Option<String> {
    match t {
        ValueType::Map { .. } => Some("{}".into()),
        ValueType::Scalar(n) => match class_of(schema, n) {
            LeafClass::Unsigned | LeafClass::Signed => Some("0".into()),
            LeafClass::Address => Some(format!("\"{ZERO_ADDRESS}\"")),
            LeafClass::Bytes32 => Some(format!("\"{ZERO_BYTES32}\"")),
            LeafClass::Bool => Some("false".into()),
            LeafClass::String => Some("\"\"".into()),
            LeafClass::Struct => {
                let st = schema.struct_type(n)?;
                let mut fields = Vec::new();
                for f in &st.fields {
                    let z = zero_cel(schema, &ValueType::parse(&f.typ))?;
                    fields.push(format!("{}: {z}", quote(&f.name).ok()?));
                }
                Some(format!("{{{}}}", fields.join(", ")))
            }
            LeafClass::Opaque => None,
        },
    }
}
