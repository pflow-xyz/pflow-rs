//! Guard expression parser and AST, ported from go-pflow's
//! `tokenmodel/guard/parser.go`.
//!
//! Precedence, lowest first: `||`, `&&`, one (non-associative) comparison,
//! `+ -`, `* / %`, unary `! -`, postfix `[i]` `.f` `(args)`. Parentheses are
//! grouping only and leave no node, exactly as in Go; a printer that needs
//! them back (Solidity, for one) re-derives them from this precedence, see
//! [`Node::precedence`].

use std::fmt;

use super::lexer::{Lexer, Token, TokenType};

/// A guard expression AST node. The variants are go-pflow's node types one
/// for one (`BinaryOp`, `UnaryOp`, `IndexExpr`, `FieldExpr`, `CallExpr`,
/// `Identifier`, `NumberLit`, `FloatLit`, `StringLit`, `BoolLit`).
#[derive(Debug, Clone, PartialEq)]
pub enum Node {
    Binary {
        op: String,
        left: Box<Node>,
        right: Box<Node>,
    },
    Unary {
        op: String,
        operand: Box<Node>,
    },
    Index {
        object: Box<Node>,
        index: Box<Node>,
    },
    Field {
        object: Box<Node>,
        field: String,
    },
    Call {
        func: String,
        args: Vec<Node>,
    },
    Identifier(String),
    Number(i64),
    Float(f64),
    Str(String),
    Bool(bool),
}

/// Binding strength of an operator class; higher binds tighter.
pub const PREC_OR: u8 = 1;
pub const PREC_AND: u8 = 2;
pub const PREC_COMPARE: u8 = 3;
pub const PREC_ADD: u8 = 4;
pub const PREC_MUL: u8 = 5;
pub const PREC_UNARY: u8 = 6;
pub const PREC_POSTFIX: u8 = 7;

/// The precedence class of a binary operator, or `None` if `op` is not one.
pub fn binary_precedence(op: &str) -> Option<u8> {
    Some(match op {
        "||" => PREC_OR,
        "&&" => PREC_AND,
        ">=" | "<=" | ">" | "<" | "==" | "!=" => PREC_COMPARE,
        "+" | "-" => PREC_ADD,
        "*" | "/" | "%" => PREC_MUL,
        _ => return None,
    })
}

impl Node {
    /// How tightly this node binds as an operand: its operator's class, or
    /// [`PREC_POSTFIX`] for anything atomic.
    pub fn precedence(&self) -> u8 {
        match self {
            Node::Binary { op, .. } => binary_precedence(op).unwrap_or(PREC_POSTFIX),
            Node::Unary { .. } => PREC_UNARY,
            _ => PREC_POSTFIX,
        }
    }

    /// The identifier at the root of a chain of index/field accesses
    /// (`balances` in `balances[a][b].x`), if there is one.
    pub fn root_identifier(&self) -> Option<&str> {
        match self {
            Node::Identifier(n) => Some(n),
            Node::Index { object, .. } | Node::Field { object, .. } => object.root_identifier(),
            _ => None,
        }
    }

    /// Calls `f` on this node and every node below it, parents first,
    /// left to right.
    pub fn walk<'a>(&'a self, f: &mut dyn FnMut(&'a Node)) {
        f(self);
        match self {
            Node::Binary { left, right, .. } => {
                left.walk(f);
                right.walk(f);
            }
            Node::Unary { operand, .. } => operand.walk(f),
            Node::Index { object, index } => {
                object.walk(f);
                index.walk(f);
            }
            Node::Field { object, .. } => object.walk(f),
            Node::Call { args, .. } => args.iter().for_each(|a| a.walk(f)),
            _ => {}
        }
    }

    /// Splits top-level `&&` into its conjuncts, left to right.
    pub fn conjuncts(&self) -> Vec<&Node> {
        match self {
            Node::Binary { op, left, right } if op == "&&" => {
                let mut v = left.conjuncts();
                v.extend(right.conjuncts());
                v
            }
            n => vec![n],
        }
    }
}

/// go-pflow's `String()`: fully parenthesized binary and unary operations,
/// used in error messages and tests.
impl fmt::Display for Node {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Node::Binary { op, left, right } => write!(f, "({left} {op} {right})"),
            Node::Unary { op, operand } => write!(f, "({op}{operand})"),
            Node::Index { object, index } => write!(f, "{object}[{index}]"),
            Node::Field { object, field } => write!(f, "{object}.{field}"),
            Node::Call { func, args } => {
                write!(f, "{func}(")?;
                for (i, a) in args.iter().enumerate() {
                    if i > 0 {
                        write!(f, ", ")?;
                    }
                    write!(f, "{a}")?;
                }
                write!(f, ")")
            }
            Node::Identifier(n) => write!(f, "{n}"),
            Node::Number(v) => write!(f, "{v}"),
            // Go's strconv.FormatFloat(v, 'g', -1, 64) for the values a
            // guard literal can hold (non-negative, short decimals).
            Node::Float(v) => write!(f, "{v}"),
            Node::Str(s) => write!(f, "{s:?}"),
            Node::Bool(b) => write!(f, "{b}"),
        }
    }
}

/// A parse failure: go-pflow's message text, and the byte offset.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{message}")]
pub struct ParseError {
    pub message: String,
    pub pos: usize,
}

const MAX_DEPTH: usize = 100;

struct Parser<'a> {
    lexer: Lexer<'a>,
    current: Token,
    peek: Token,
    error: Option<ParseError>,
    depth: usize,
}

/// Parses a guard expression into its AST. An empty or all-whitespace input
/// is an error here; [`super::compile`] is where an empty guard means "no
/// guard".
pub fn parse(input: &str) -> Result<Node, ParseError> {
    let mut lexer = Lexer::new(input);
    let current = lexer.next_token();
    let peek = lexer.next_token();
    let mut p = Parser {
        lexer,
        current,
        peek,
        error: None,
        depth: 0,
    };
    let node = p.parse_expression();
    if let Some(e) = p.error {
        return Err(e);
    }
    let node = node.expect("no node without an error");
    match p.current.typ {
        TokenType::Eof => Ok(node),
        TokenType::Illegal => Err(ParseError {
            message: format!(
                "illegal character at position {}: {:?}",
                p.current.pos, p.current.literal
            ),
            pos: p.current.pos,
        }),
        _ => Err(ParseError {
            message: format!(
                "unexpected token at position {}: {:?}",
                p.current.pos, p.current.literal
            ),
            pos: p.current.pos,
        }),
    }
}

impl Parser<'_> {
    fn next(&mut self) {
        let peek = self.lexer.next_token();
        self.current = std::mem::replace(&mut self.peek, peek);
    }

    fn fail(&mut self, msg: String) -> Option<Node> {
        if self.error.is_none() {
            self.error = Some(ParseError {
                message: format!("parse error at position {}: {}", self.current.pos, msg),
                pos: self.current.pos,
            });
        }
        None
    }

    fn parse_expression(&mut self) -> Option<Node> {
        self.depth += 1;
        let out = if self.depth > MAX_DEPTH {
            self.fail("expression too deeply nested".into())
        } else {
            self.parse_or()
        };
        self.depth -= 1;
        out
    }

    fn binary_loop(
        &mut self,
        ops: &[TokenType],
        next: fn(&mut Self) -> Option<Node>,
    ) -> Option<Node> {
        let mut left = next(self)?;
        while ops.contains(&self.current.typ) {
            let op = self.current.literal.clone();
            self.next();
            let right = next(self)?;
            left = Node::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Some(left)
    }

    fn parse_or(&mut self) -> Option<Node> {
        self.binary_loop(&[TokenType::Or], Self::parse_and)
    }

    fn parse_and(&mut self) -> Option<Node> {
        self.binary_loop(&[TokenType::And], Self::parse_comparison)
    }

    fn parse_comparison(&mut self) -> Option<Node> {
        use TokenType as T;
        let left = self.parse_additive()?;
        if matches!(
            self.current.typ,
            T::Gte | T::Lte | T::Gt | T::Lt | T::Eq | T::Neq
        ) {
            let op = self.current.literal.clone();
            self.next();
            let right = self.parse_additive()?;
            return Some(Node::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
            });
        }
        Some(left)
    }

    fn parse_additive(&mut self) -> Option<Node> {
        self.binary_loop(
            &[TokenType::Plus, TokenType::Minus],
            Self::parse_multiplicative,
        )
    }

    fn parse_multiplicative(&mut self) -> Option<Node> {
        self.binary_loop(
            &[TokenType::Star, TokenType::Slash, TokenType::Percent],
            Self::parse_unary,
        )
    }

    fn parse_unary(&mut self) -> Option<Node> {
        if matches!(self.current.typ, TokenType::Not | TokenType::Minus) {
            let op = self.current.literal.clone();
            self.next();
            let operand = self.parse_unary()?;
            return Some(Node::Unary {
                op,
                operand: Box::new(operand),
            });
        }
        self.parse_postfix()
    }

    fn parse_postfix(&mut self) -> Option<Node> {
        let mut left = self.parse_primary()?;
        loop {
            match self.current.typ {
                TokenType::LBracket => {
                    self.next();
                    let index = self.parse_expression()?;
                    if self.current.typ != TokenType::RBracket {
                        return self.fail("expected ']'".into());
                    }
                    self.next();
                    left = Node::Index {
                        object: Box::new(left),
                        index: Box::new(index),
                    };
                }
                TokenType::Dot => {
                    self.next();
                    if self.current.typ != TokenType::Identifier {
                        return self.fail("expected identifier after '.'".into());
                    }
                    let field = self.current.literal.clone();
                    self.next();
                    left = Node::Field {
                        object: Box::new(left),
                        field,
                    };
                }
                TokenType::LParen => {
                    let Node::Identifier(func) = left else {
                        return self.fail("expected function name before '('".into());
                    };
                    self.next();
                    let args = self.parse_arguments()?;
                    if self.current.typ != TokenType::RParen {
                        return self.fail("expected ')'".into());
                    }
                    self.next();
                    left = Node::Call { func, args };
                }
                _ => return Some(left),
            }
        }
    }

    fn parse_arguments(&mut self) -> Option<Vec<Node>> {
        let mut args = Vec::new();
        if self.current.typ == TokenType::RParen {
            return Some(args);
        }
        args.push(self.parse_expression()?);
        while self.current.typ == TokenType::Comma {
            self.next();
            args.push(self.parse_expression()?);
        }
        Some(args)
    }

    fn parse_primary(&mut self) -> Option<Node> {
        use TokenType as T;
        let lit = self.current.literal.clone();
        let node = match self.current.typ {
            T::Identifier => Node::Identifier(lit),
            T::Number if lit.contains('.') => match lit.parse::<f64>() {
                Ok(v) => Node::Float(v),
                Err(_) => return self.fail(format!("invalid number: {lit}")),
            },
            T::Number => match lit.parse::<i64>() {
                Ok(v) => Node::Number(v),
                Err(_) => return self.fail(format!("invalid number: {lit}")),
            },
            T::String => Node::Str(lit),
            T::True => Node::Bool(true),
            T::False => Node::Bool(false),
            T::LParen => {
                self.next();
                let expr = self.parse_expression()?;
                if self.current.typ != T::RParen {
                    return self.fail("expected ')'".into());
                }
                self.next();
                return Some(expr);
            }
            T::Illegal => return self.fail(format!("illegal character: {lit:?}")),
            _ => return self.fail(format!("unexpected token: {lit:?}")),
        };
        self.next();
        Some(node)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str) -> String {
        parse(s).unwrap().to_string()
    }

    // go-pflow tokenmodel/guard/guard_test.go TestParser, verbatim.
    #[test]
    fn go_pflow_test_parser() {
        let cases = [
            ("true", "true"),
            ("false", "false"),
            ("123", "123"),
            ("foo", "foo"),
            ("a && b", "(a && b)"),
            ("a || b", "(a || b)"),
            ("a && b || c", "((a && b) || c)"),
            ("a || b && c", "(a || (b && c))"),
            ("x >= 10", "(x >= 10)"),
            ("a[b]", "a[b]"),
            ("a.b", "a.b"),
            ("a[b][c]", "a[b][c]"),
            ("a.b.c", "a.b.c"),
            ("f()", "f()"),
            ("f(x)", "f(x)"),
            ("f(x, y)", "f(x, y)"),
            ("!x", "(!x)"),
            ("!!x", "(!(!x))"),
            ("a + b", "(a + b)"),
            ("a + b * c", "(a + (b * c))"),
            ("(a + b) * c", "((a + b) * c)"),
            ("-x", "(-x)"),
            ("a - -b", "(a - (-b))"),
        ];
        for (input, want) in cases {
            assert_eq!(p(input), want, "input {input:?}");
        }
    }

    #[test]
    fn more_shapes() {
        assert_eq!(p("1.5"), "1.5");
        assert_eq!(p("'x' == \"x\""), "(\"x\" == \"x\")");
        assert_eq!(
            p("balances[from] >= amount && to != address(0)"),
            "((balances[from] >= amount) && (to != address(0)))"
        );
    }

    #[test]
    fn errors_match_go_text() {
        assert_eq!(
            parse("a > 0 & b > 0").unwrap_err().message,
            "illegal character at position 6: \"&\""
        );
        assert!(parse("a >")
            .unwrap_err()
            .message
            .starts_with("parse error at position 3"));
        assert!(parse("a b")
            .unwrap_err()
            .message
            .starts_with("unexpected token at position 2"));
        assert!(parse("(a").unwrap_err().message.contains("expected ')'"));
        assert!(parse("a[1").unwrap_err().message.contains("expected ']'"));
        assert!(parse("1(2)")
            .unwrap_err()
            .message
            .contains("expected function name"));
        assert!(parse("").is_err());
    }

    #[test]
    fn depth_limit() {
        let deep = "(".repeat(150) + "a" + &")".repeat(150);
        assert!(parse(&deep)
            .unwrap_err()
            .message
            .contains("too deeply nested"));
        let ok = "(".repeat(50) + "a" + &")".repeat(50);
        assert!(parse(&ok).is_ok());
    }

    #[test]
    fn comparisons_do_not_chain() {
        assert!(parse("a < b < c").is_err());
    }

    #[test]
    fn conjuncts_and_roots() {
        let n = parse("a && (b || c) && d[e].f").unwrap();
        let c = n.conjuncts();
        assert_eq!(c.len(), 3);
        assert_eq!(c[2].root_identifier(), Some("d"));
    }
}
