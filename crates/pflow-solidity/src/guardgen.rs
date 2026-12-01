//! Guard AST → Solidity `require` statements, ported from go-pflow's
//! `codegen/solidity/guardgen.go` (and bitwrap-io's copy of it).
//!
//! The guard is parsed by [`pflow_tokenmodel::guard`] and printed from its
//! AST; nothing is pasted from the source text. Top-level `&&` becomes one
//! `require` per conjunct, `caller` becomes `msg.sender`, and each
//! `require` carries the error message go-pflow's pattern rules pick.
//!
//! Two deliberate differences from the Go printer, both only visible on
//! guards none of the ERC examples use:
//!
//! - **Parentheses are kept where they matter.** go-pflow's parser drops
//!   grouping and its printer never adds it back, so `(a + b) * c` is
//!   emitted as `a + b * c` and `!(a == b)` as `!a == b`. This printer
//!   re-inserts the parentheses the AST's precedence requires, and around a
//!   comparison inside a comparison (Solidity orders `==` below `<`, the
//!   guard grammar has one comparison level).
//! - **No string fallback.** When go-pflow's AST translation fails it falls
//!   back to splitting the source on `&&` and pasting the pieces into
//!   `require(...)`. Here a guard that does not parse, or has no Solidity
//!   equivalent, is an error ([`GuardError`]). The untranslatable set is
//!   go-pflow's (`untranslatable` in guardgen.go: decimal literals, `/`,
//!   `%`) plus unary minus, which a `uint256` has no meaning for.

use std::collections::BTreeMap;

use pflow_tokenmodel::guard::{self, parser, Node};

use crate::codegen::infer_param_type;

/// Why a guard could not be translated.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum GuardError {
    #[error("guard {guard:?}: {message}")]
    Parse { guard: String, message: String },
    #[error("guard {guard:?}: {message}")]
    Untranslatable { guard: String, message: String },
}

/// Translates guards to `require` statements. Stateless; a struct for
/// parity with go-pflow's `GuardTranslator`.
#[derive(Debug, Default, Clone)]
pub struct GuardTranslator;

impl GuardTranslator {
    pub fn new() -> Self {
        GuardTranslator
    }

    /// The `require(...)` statements for `expr`, one per top-level
    /// conjunct; none for an empty guard.
    pub fn translate_guard(&self, expr: &str) -> Result<Vec<String>, GuardError> {
        let Some(ast) = compile(expr)? else {
            return Ok(Vec::new());
        };
        untranslatable(&ast).map_err(|message| GuardError::Untranslatable {
            guard: expr.to_string(),
            message,
        })?;
        Ok(ast
            .conjuncts()
            .into_iter()
            .map(|clause| {
                format!(
                    "require({}, \"{}\");",
                    to_solidity(clause),
                    escape(&error_message(clause))
                )
            })
            .collect())
    }

    /// Parameter names a guard reads, with their inferred Solidity types:
    /// every identifier except `caller` and go-pflow's fixed list of
    /// well-known state names (`balances`, `allowances`, ...). The code
    /// generator also drops the schema's own state names.
    pub fn extract_parameters(&self, expr: &str) -> Result<BTreeMap<String, String>, GuardError> {
        let mut out = BTreeMap::new();
        if let Some(ast) = compile(expr)? {
            for name in guard::identifiers(&ast) {
                if name != "caller" && is_likely_parameter(&name) {
                    let t = infer_param_type(&name).to_string();
                    out.insert(name, t);
                }
            }
        }
        Ok(out)
    }
}

fn compile(expr: &str) -> Result<Option<Node>, GuardError> {
    guard::compile(expr).map_err(|e| GuardError::Parse {
        guard: expr.to_string(),
        message: e.message,
    })
}

fn escape(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

/// The first part of `node` Solidity would compute differently from the
/// guard, if any.
pub fn untranslatable(node: &Node) -> Result<(), String> {
    let mut err = None;
    node.walk(&mut |n| {
        if err.is_some() {
            return;
        }
        match n {
            Node::Float(v) => {
                err = Some(format!(
                    "fractional literal {v} has no Solidity integer equivalent"
                ))
            }
            Node::Binary { op, .. } if op == "/" || op == "%" => {
                err = Some(format!(
                "operator {op} is not translated: guard divides as float64, Solidity as integers"
            ))
            }
            Node::Unary { op, .. } if op == "-" => {
                err = Some("unary minus is not translated: uint256 has no negation".to_string())
            }
            _ => {}
        }
    });
    err.map_or(Ok(()), Err)
}

/// Prints a guard sub-expression as Solidity.
pub fn to_solidity(node: &Node) -> String {
    let mut s = String::new();
    print(node, 0, &mut s);
    s
}

fn print(node: &Node, min_prec: u8, out: &mut String) {
    let wrap = node.precedence() < min_prec;
    if wrap {
        out.push('(');
    }
    match node {
        Node::Binary { op, left, right } => {
            let p = node.precedence();
            let cmp = p == parser::PREC_COMPARE;
            // Left-associative: the left child may share our level; the
            // right child must bind tighter. A comparison operand that is
            // itself a comparison always gets parentheses.
            print(left, if cmp { p + 1 } else { p }, out);
            out.push(' ');
            out.push_str(op);
            out.push(' ');
            print(right, p + 1, out);
        }
        Node::Unary { op, operand } => {
            out.push_str(op);
            print(operand, parser::PREC_UNARY, out);
        }
        Node::Index { object, index } => {
            print(object, parser::PREC_POSTFIX, out);
            out.push('[');
            print(index, 0, out);
            out.push(']');
        }
        Node::Field { object, field } => {
            print(object, parser::PREC_POSTFIX, out);
            out.push('.');
            out.push_str(field);
        }
        Node::Call { func, args } => {
            out.push_str(func);
            out.push('(');
            for (i, a) in args.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                print(a, 0, out);
            }
            out.push(')');
        }
        Node::Identifier(name) if name == "caller" => out.push_str("msg.sender"),
        Node::Identifier(name) => out.push_str(name),
        Node::Number(v) => out.push_str(&v.to_string()),
        Node::Float(v) => out.push_str(&v.to_string()),
        Node::Str(v) => {
            out.push('"');
            out.push_str(&escape(v));
            out.push('"');
        }
        Node::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
    }
    if wrap {
        out.push(')');
    }
}

/// go-pflow's `generateErrorMessage`: a human-readable message for one
/// clause, from the same pattern rules in the same order.
fn error_message(node: &Node) -> String {
    let Node::Binary { op, left, right } = node else {
        return "precondition failed".into();
    };
    if op == ">=" {
        match left.root_identifier() {
            Some("balances") => return "insufficient balance".into(),
            Some("allowances") => return "insufficient allowance".into(),
            Some(r) if r.contains("Balances") => return "insufficient balance".into(),
            _ => {}
        }
    }
    if op == "!=" {
        if let Node::Call { func, args } = right.as_ref() {
            if func == "address" && matches!(args.first(), Some(Node::Number(0))) {
                return "zero address".into();
            }
        }
    }
    if op == "==" || op == "||" {
        let l = to_solidity(left);
        if l.contains("caller")
            || l.contains("msg.sender")
            || l.contains("operators")
            || l.contains("Approved")
        {
            return "not authorized".into();
        }
    }
    let expr = to_solidity(node);
    if expr.len() > 40 {
        "precondition failed".into()
    } else {
        expr
    }
}

/// go-pflow's `isLikelyParameter`: true unless `name` is one of the state
/// names its ERC examples use.
fn is_likely_parameter(name: &str) -> bool {
    !matches!(
        name,
        "balances"
            | "allowances"
            | "operators"
            | "tokenBalances"
            | "tokenSupply"
            | "tokenApproved"
            | "vaultTotalAssets"
            | "vaultTotalShares"
            | "vaultShares"
            | "vestSchedules"
            | "vestClaimed"
            | "vestCreators"
            | "vestTotalLocked"
            | "totalSupply"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    // go-pflow codegen/solidity/guardgen_test.go TestGuardTranslator.
    #[test]
    fn go_pflow_test_guard_translator() {
        let t = GuardTranslator::new();
        let cases: &[(&str, &str, Option<&[&str]>)] = &[
            (
                "simple comparison",
                "balances[from] >= amount",
                Some(&[r#"require(balances[from] >= amount, "insufficient balance");"#]),
            ),
            (
                "multiple conditions",
                "balances[from] >= amount && to != address(0)",
                Some(&[
                    r#"require(balances[from] >= amount, "insufficient balance");"#,
                    r#"require(to != address(0), "zero address");"#,
                ]),
            ),
            (
                "authorization check",
                "caller == from || operators[from][caller]",
                Some(&[
                    r#"require(msg.sender == from || operators[from][msg.sender], "not authorized");"#,
                ]),
            ),
            (
                "allowance check",
                "allowances[from][caller] >= amount",
                Some(&[
                    r#"require(allowances[from][msg.sender] >= amount, "insufficient allowance");"#,
                ]),
            ),
            ("empty guard", "", Some(&[])),
            (
                "fractional literal has no uint256 form",
                "balances[from] >= amount * 1.5",
                None,
            ),
            (
                "division is float in guard, integer in Solidity",
                "balances[from] / 2 >= amount",
                None,
            ),
            (
                "remainder likewise",
                "to != address(0) && amount % 2 == 0",
                None,
            ),
        ];
        for (name, guard, want) in cases {
            let got = t.translate_guard(guard);
            match want {
                None => assert!(got.is_err(), "{name}: want error, got {got:?}"),
                Some(want) => assert_eq!(got.unwrap(), *want, "{name}"),
            }
        }
    }

    // go-pflow guardgen_test.go TestExtractParameters.
    #[test]
    fn go_pflow_test_extract_parameters() {
        let t = GuardTranslator::new();
        let cases: &[(&str, &[&str])] = &[
            (
                "balances[from] >= amount && to != address(0)",
                &["from", "to", "amount"],
            ),
            (
                "balances[from] >= amount && allowances[from][caller] >= amount",
                &["from", "amount"],
            ),
            (
                "caller == from || operators[from][caller] || tokenApproved[id] == caller",
                &["from", "id"],
            ),
        ];
        for (guard, want) in cases {
            let params = t.extract_parameters(guard).unwrap();
            for w in *want {
                assert!(
                    params.contains_key(*w),
                    "{guard}: missing {w}, got {params:?}"
                );
            }
            assert!(!params.contains_key("caller"));
            for name in params.keys() {
                for prefix in ["balance", "allowance", "operator", "token"] {
                    assert!(
                        !name.starts_with(prefix),
                        "{guard}: state name {name} in params"
                    );
                }
            }
        }
    }

    // go-pflow codegen_test.go TestGuardTranslation exercised the legacy
    // string translator; the same inputs through the AST one.
    #[test]
    fn go_pflow_test_guard_translation() {
        let t = GuardTranslator::new();
        for (guard, contain) in [
            (
                "balances[from] >= amount",
                "require(balances[from] >= amount",
            ),
            ("to != address(0)", "require(to != address(0)"),
            ("caller == from || operators[from][caller]", "msg.sender"),
        ] {
            let joined = t.translate_guard(guard).unwrap().join(" ");
            assert!(joined.contains(contain), "{guard}: {joined}");
        }
    }

    #[test]
    fn grouping_survives() {
        let t = GuardTranslator::new();
        assert_eq!(
            t.translate_guard("(a + b) * c > d").unwrap(),
            [r#"require((a + b) * c > d, "(a + b) * c > d");"#]
        );
        assert_eq!(
            t.translate_guard("!(a == b)").unwrap(),
            [r#"require(!(a == b), "precondition failed");"#]
        );
        assert_eq!(
            t.translate_guard("a - (b - c) > 0").unwrap()[0],
            r#"require(a - (b - c) > 0, "a - (b - c) > 0");"#
        );
        assert_eq!(
            t.translate_guard("a - b - c > 0").unwrap()[0],
            r#"require(a - b - c > 0, "a - b - c > 0");"#
        );
        assert_eq!(
            t.translate_guard("(a < b) == c").unwrap()[0],
            r#"require((a < b) == c, "(a < b) == c");"#
        );
        // A nested && under || keeps its meaning without parentheses.
        assert_eq!(
            t.translate_guard("x || a && b").unwrap()[0],
            r#"require(x || a && b, "x || a && b");"#
        );
        assert_eq!(
            t.translate_guard("(x || a) && b").unwrap(),
            [
                r#"require(x || a, "x || a");"#,
                r#"require(b, "precondition failed");"#
            ]
        );
    }

    #[test]
    fn string_literals_are_escaped_and_minus_refused() {
        let t = GuardTranslator::new();
        assert_eq!(
            t.translate_guard(r#"name == 'a"b'"#).unwrap()[0],
            r#"require(name == "a\"b", "name == \"a\\\"b\"");"#
        );
        assert!(matches!(
            t.translate_guard("a - -b > 0"),
            Err(GuardError::Untranslatable { .. })
        ));
        assert!(matches!(
            t.translate_guard("a >"),
            Err(GuardError::Parse { .. })
        ));
    }
}
