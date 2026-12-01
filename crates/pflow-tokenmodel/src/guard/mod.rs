//! Guard expressions: the lexer, parser and AST of go-pflow's
//! `tokenmodel/guard`, ported, plus an evaluator with contract semantics.
//!
//! - [`lexer`] and [`parser`] follow `lexer.go` and `parser.go` token for
//!   token, including the error texts, the 100-level nesting limit and the
//!   rule that a stray `&` or `|` is an error rather than the end of input.
//! - [`Node`] is go-pflow's AST, one variant per Go node type, and its
//!   `Display` is Go's `String()`.
//! - [`eval`] is **not** go-pflow's float64 `Eval`: it computes as a
//!   compiled contract does (checked unsigned integers, typed addresses and
//!   booleans, storage through an [`Env`]). See its module doc.
//!
//! Shared by the contract backends (`pflow-solidity` and its siblings) so
//! each translates and executes guards from one AST.

pub mod eval;
pub mod lexer;
pub mod parser;

pub use eval::{eval, eval_guard, Address, Bindings, Env, EvalError, Value};
pub use lexer::{tokenize, Token, TokenType};
pub use parser::{parse, Node, ParseError};

/// go-pflow's `guard.Compile`, with an empty (or all-whitespace) guard
/// meaning "no guard" (`Ok(None)`) rather than an error, which is how every
/// caller in go-pflow treats `Action.Guard == ""`.
pub fn compile(expr: &str) -> Result<Option<Node>, ParseError> {
    if expr.trim().is_empty() {
        return Ok(None);
    }
    parse(expr).map(Some)
}

/// The distinct identifiers in `node`, in first-appearance order, excluding
/// function names (`address` in `address(0)`) and field names.
pub fn identifiers(node: &Node) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    node.walk(&mut |n| {
        if let Node::Identifier(name) = n {
            if !out.iter().any(|o| o == name) {
                out.push(name.clone());
            }
        }
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compile_empty_is_no_guard() {
        assert_eq!(compile("  "), Ok(None));
        assert!(compile("a >").is_err());
    }

    #[test]
    fn identifiers_in_order() {
        let n = parse("caller == from || operators[from][caller] || tokenApproved[id] == caller")
            .unwrap();
        assert_eq!(
            identifiers(&n),
            vec!["caller", "from", "operators", "tokenApproved", "id"]
        );
        let n = parse("to != address(0) && s.revocable").unwrap();
        assert_eq!(identifiers(&n), vec!["to", "s"]);
    }
}
