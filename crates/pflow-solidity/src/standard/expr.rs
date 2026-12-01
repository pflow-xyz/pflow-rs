//! Guard expressions as Solidity, with the firing rule's integer semantics.
//!
//! The canonical nets compute with CEL's integers: every value is an
//! `int64`, guard arithmetic that leaves `int64` is an evaluation error
//! (`guard_error`), and a difference may be negative. A contract stores
//! `uint256`. So arithmetic is printed through the generated helpers
//! (`_pflowAdd`, `_pflowSub`, `_pflowMul`, `_pflowDiv`, `_pflowMod`) over
//! `int256`, each of which reverts `PflowGuardError()` when an operand or
//! the result leaves `int64`, and a comparison with an arithmetic side
//! compares as `int256`. Everything else prints natively: addresses,
//! booleans, bytes32, mappings, struct fields and comparisons of plain
//! values.
//!
//! The ACL built-ins print over the ACL places: `hasRole(r, a)` is
//! `roles[r][a]` and `getRoleAdmin(r)` is `roleAdmin[r]`, as
//! `pflow_tokenmodel::acl` desugars them. `len(x)` is `x.length`.

use pflow_tokenmodel::guard::Node;

use super::EmitError;

/// How an identifier prints in the current context.
pub trait Names {
    fn name(&self, ident: &str) -> String;
}

impl<F: Fn(&str) -> String> Names for F {
    fn name(&self, ident: &str) -> String {
        self(ident)
    }
}

/// Prints guard sub-expressions as Solidity, naming identifiers through
/// `names`.
pub struct Printer<'a> {
    pub names: &'a dyn Names,
}

const ARITH: &[&str] = &["+", "-", "*", "/", "%"];
const COMPARE: &[&str] = &["==", "!=", "<", "<=", ">", ">="];

/// Whether `n` is integer arithmetic (its value is computed, not read).
pub fn is_arith(n: &Node) -> bool {
    match n {
        Node::Binary { op, .. } => ARITH.contains(&op.as_str()),
        Node::Unary { op, .. } => op == "-",
        _ => false,
    }
}

fn helper(op: &str) -> &'static str {
    match op {
        "+" => "_pflowAdd",
        "-" => "_pflowSub",
        "*" => "_pflowMul",
        "/" => "_pflowDiv",
        _ => "_pflowMod",
    }
}

impl Printer<'_> {
    /// A boolean expression.
    pub fn cond(&self, n: &Node) -> Result<String, EmitError> {
        Ok(match n {
            Node::Binary { op, left, right } if op == "&&" || op == "||" => {
                format!("({} {op} {})", self.cond(left)?, self.cond(right)?)
            }
            Node::Binary { op, left, right } if COMPARE.contains(&op.as_str()) => {
                if is_arith(left) || is_arith(right) {
                    format!("({} {op} {})", self.int(left)?, self.int(right)?)
                } else {
                    format!("({} {op} {})", self.raw(left)?, self.raw(right)?)
                }
            }
            Node::Unary { op, operand } if op == "!" => format!("!{}", self.cond(operand)?),
            _ => self.raw(n)?,
        })
    }

    /// An expression of its own Solidity type. Arithmetic is computed in
    /// `int64` and converted back with `_pflowU`, which refuses a negative
    /// result.
    pub fn raw(&self, n: &Node) -> Result<String, EmitError> {
        Ok(match n {
            Node::Identifier(name) => self.names.name(name),
            Node::Number(v) => v.to_string(),
            Node::Bool(b) => b.to_string(),
            Node::Str(s) => {
                return Err(EmitError::Unsupported(format!(
                    "string literal {s:?} in a guard"
                )))
            }
            Node::Float(f) => {
                return Err(EmitError::Unsupported(format!(
                    "fractional literal {f} in a guard"
                )))
            }
            Node::Index { object, index } => format!("{}[{}]", self.raw(object)?, self.raw(index)?),
            Node::Field { object, field } => format!("{}.{field}", self.raw(object)?),
            Node::Call { func, args } => self.call(func, args)?,
            n if is_arith(n) => format!("_pflowU({})", self.int(n)?),
            n => self.cond(n)?,
        })
    }

    /// An `int256` expression whose value is checked to stay in `int64`.
    pub fn int(&self, n: &Node) -> Result<String, EmitError> {
        Ok(match n {
            Node::Binary { op, left, right } if ARITH.contains(&op.as_str()) => {
                format!("{}({}, {})", helper(op), self.int(left)?, self.int(right)?)
            }
            Node::Unary { op, operand } if op == "-" => {
                format!("_pflowSub(int256(0), {})", self.int(operand)?)
            }
            Node::Number(v) => format!("int256({v})"),
            n => format!("int256(uint256({}))", self.raw(n)?),
        })
    }

    fn call(&self, func: &str, args: &[Node]) -> Result<String, EmitError> {
        let a = |i: usize| -> Result<String, EmitError> {
            args.get(i).map(|n| self.raw(n)).unwrap_or_else(|| {
                Err(EmitError::Unsupported(format!(
                    "{func} with {} arguments",
                    args.len()
                )))
            })
        };
        Ok(match (func, args.len()) {
            ("address", 1) => {
                format!("address(uint160({}))", a(0)?).replace("address(uint160(0))", "address(0)")
            }
            ("hasRole", 2) => format!("{}[{}][{}]", self.names.name("roles"), a(0)?, a(1)?),
            ("getRoleAdmin", 1) => format!("{}[{}]", self.names.name("roleAdmin"), a(0)?),
            ("len", 1) => format!("{}.length", a(0)?),
            _ => {
                return Err(EmitError::Unsupported(format!(
                    "function {func}/{} in a guard",
                    args.len()
                )))
            }
        })
    }
}

/// The top-level `||` disjuncts of `n`.
pub fn disjuncts(n: &Node) -> Vec<&Node> {
    match n {
        Node::Binary { op, left, right } if op == "||" => {
            let mut v = disjuncts(left);
            v.extend(disjuncts(right));
            v
        }
        n => vec![n],
    }
}

/// Every identifier `n` reads (not function or field names).
pub fn idents(n: &Node) -> Vec<String> {
    pflow_tokenmodel::guard::identifiers(n)
}

#[cfg(test)]
mod tests {
    use super::*;
    use pflow_tokenmodel::guard::parse;

    fn p(src: &str) -> String {
        let names = |s: &str| {
            if s == "caller" {
                "msg.sender".to_string()
            } else {
                s.to_string()
            }
        };
        Printer { names: &names }
            .cond(&parse(src).unwrap())
            .unwrap()
    }

    #[test]
    fn plain_and_arithmetic_comparisons() {
        assert_eq!(p("to != address(0)"), "(to != address(0))");
        assert_eq!(
            p("balances[caller] >= value"),
            "(balances[msg.sender] >= value)"
        );
        assert_eq!(
            p("shares == assets * (totalSupply + 1) / (totalAssets + 1)"),
            "(int256(uint256(shares)) == _pflowDiv(_pflowMul(int256(uint256(assets)), _pflowAdd(int256(uint256(totalSupply)), int256(1))), _pflowAdd(int256(uint256(totalAssets)), int256(1))))"
        );
        assert_eq!(p("hasRole(role, account)"), "roles[role][account]");
        assert_eq!(p("!hasRole(role, account)"), "!roles[role][account]");
        assert_eq!(
            p("len(ids) == len(values)"),
            "(ids.length == values.length)"
        );
        assert_eq!(
            p("(caller == from && x == 0) || y"),
            "(((msg.sender == from) && (x == 0)) || y)"
        );
    }
}
