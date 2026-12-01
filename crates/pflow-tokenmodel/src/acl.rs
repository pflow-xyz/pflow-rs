//! Access control in the net: OpenZeppelin's `Ownable` and `AccessControl`
//! as data places and guard conjuncts.
//!
//! The ACL state is ordinary places, so it is part of the marking and the
//! model: `owner: address` ([`OWNER`]), `roles:
//! map[bytes32]map[address]bool` ([`ROLES`]) and `roleAdmin:
//! map[bytes32]bytes32` ([`ROLE_ADMIN`]). An allow or deny list is a role,
//! not a third mechanism.
//!
//! An [`Action::access`] modifier desugars to a guard conjunct over those
//! places ([`access_guard`]):
//!
//! ```text
//! onlyOwner      ->  caller == owner
//! onlyRole(R)    ->  hasRole(R, caller)  ->  roles[R][caller]
//! ```
//!
//! and in any guard [`desugar`] rewrites the built-ins that read them:
//!
//! ```text
//! hasRole(r, a)      ->  roles[r][a]
//! getRoleAdmin(r)    ->  roleAdmin[r]
//! MINTER_ROLE        ->  "0x9f2df0fe…"   (a declared Role's bytes32 id)
//! ```
//!
//! A missing `roles` entry reads as `false` and a missing `roleAdmin`
//! entry as the zero bytes32, which is `DEFAULT_ADMIN_ROLE`, exactly as
//! OpenZeppelin's storage reads.

use crate::guard::{self, Node};
use crate::schema::{Action, Schema};

/// The place holding the `Ownable` owner.
pub const OWNER: &str = "owner";
/// The place holding role membership, `map[bytes32]map[address]bool`.
pub const ROLES: &str = "roles";
/// The place holding each role's admin role, `map[bytes32]bytes32`.
pub const ROLE_ADMIN: &str = "roleAdmin";
/// The binding that names who sends the transaction.
pub const CALLER: &str = "caller";
/// `DEFAULT_ADMIN_ROLE`'s id: bytes32 zero.
pub const DEFAULT_ADMIN_ROLE_ID: &str =
    "0x0000000000000000000000000000000000000000000000000000000000000000";

/// An action's access modifier, parsed.
#[derive(Debug, Clone, PartialEq)]
pub enum Access {
    /// No modifier: anyone may fire it (its guard still applies).
    Anyone,
    /// `onlyOwner`.
    OnlyOwner,
    /// `onlyRole(R)`, with `R` as written (a role name or an expression).
    OnlyRole(Node),
}

impl Access {
    /// The modifier's name, `onlyOwner` or `onlyRole`; `None` for anyone.
    pub fn modifier(&self) -> Option<&'static str> {
        match self {
            Access::Anyone => None,
            Access::OnlyOwner => Some("onlyOwner"),
            Access::OnlyRole(_) => Some("onlyRole"),
        }
    }
}

/// An access modifier or ACL built-in the schema cannot support.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct AclError(pub String);

fn err(s: impl Into<String>) -> AclError {
    AclError(s.into())
}

/// Parses an [`Action::access`] string.
pub fn parse_access(s: &str) -> Result<Access, AclError> {
    let node = match guard::compile(s) {
        Ok(None) => return Ok(Access::Anyone),
        Ok(Some(n)) => n,
        Err(e) => return Err(err(format!("access {s:?}: {e}"))),
    };
    match node {
        Node::Identifier(n) if n == "onlyOwner" => Ok(Access::OnlyOwner),
        Node::Call { func, mut args } if func == "onlyRole" && args.len() == 1 => {
            Ok(Access::OnlyRole(args.remove(0)))
        }
        _ => Err(err(format!(
            "access {s:?}: want onlyOwner or onlyRole(ROLE)"
        ))),
    }
}

fn need_state(schema: &Schema, id: &str, typ: &str, what: &str) -> Result<(), AclError> {
    match schema.state_by_id(id) {
        Some(st) if st.is_data() && st.typ == typ => Ok(()),
        Some(st) => Err(err(format!(
            "{what} needs place {id}: {typ}, but {id} is {}",
            if st.is_token() {
                "a token place"
            } else {
                st.typ.as_str()
            }
        ))),
        None => Err(err(format!("{what} needs a place {id}: {typ}"))),
    }
}

const ROLES_TYPE: &str = "map[bytes32]map[address]bool";
const ROLE_ADMIN_TYPE: &str = "map[bytes32]bytes32";

/// Rewrites the ACL built-ins in a guard: `hasRole(r, a)` to
/// `roles[r][a]`, `getRoleAdmin(r)` to `roleAdmin[r]`, and a declared
/// role's name to its bytes32 id (a string literal). Everything else is
/// unchanged.
pub fn desugar(node: &Node, schema: &Schema) -> Result<Node, AclError> {
    let d = |n: &Node| desugar(n, schema);
    Ok(match node {
        Node::Call { func, args } if func == "hasRole" => {
            need_state(schema, ROLES, ROLES_TYPE, "hasRole")?;
            let [r, a] = args.as_slice() else {
                return Err(err("hasRole takes (role, account)"));
            };
            index(index(ident(ROLES), d(r)?), d(a)?)
        }
        Node::Call { func, args } if func == "getRoleAdmin" => {
            need_state(schema, ROLE_ADMIN, ROLE_ADMIN_TYPE, "getRoleAdmin")?;
            let [r] = args.as_slice() else {
                return Err(err("getRoleAdmin takes (role)"));
            };
            index(ident(ROLE_ADMIN), d(r)?)
        }
        Node::Identifier(name) => match schema.role_by_name(name) {
            Some(role) if schema.state_by_id(name).is_none() => Node::Str(role.id.clone()),
            _ => node.clone(),
        },
        Node::Binary { op, left, right } => Node::Binary {
            op: op.clone(),
            left: Box::new(d(left)?),
            right: Box::new(d(right)?),
        },
        Node::Unary { op, operand } => Node::Unary {
            op: op.clone(),
            operand: Box::new(d(operand)?),
        },
        Node::Index { object, index: i } => index(d(object)?, d(i)?),
        Node::Field { object, field } => Node::Field {
            object: Box::new(d(object)?),
            field: field.clone(),
        },
        Node::Call { func, args } => Node::Call {
            func: func.clone(),
            args: args.iter().map(d).collect::<Result<_, _>>()?,
        },
        _ => node.clone(),
    })
}

fn ident(s: &str) -> Node {
    Node::Identifier(s.to_string())
}

fn index(object: Node, i: Node) -> Node {
    Node::Index {
        object: Box::new(object),
        index: Box::new(i),
    }
}

fn and(l: Node, r: Node) -> Node {
    Node::Binary {
        op: "&&".into(),
        left: Box::new(l),
        right: Box::new(r),
    }
}

/// The guard conjunct an action's access modifier desugars to, or `None`
/// when anyone may fire it.
pub fn access_guard(schema: &Schema, action: &Action) -> Result<Option<Node>, AclError> {
    match parse_access(&action.access)? {
        Access::Anyone => Ok(None),
        Access::OnlyOwner => {
            need_state(schema, OWNER, "address", "onlyOwner")?;
            Ok(Some(Node::Binary {
                op: "==".into(),
                left: Box::new(ident(CALLER)),
                right: Box::new(ident(OWNER)),
            }))
        }
        Access::OnlyRole(r) => {
            if let Node::Identifier(name) = &r {
                if schema.role_by_name(name).is_none() && name.ends_with("_ROLE") {
                    return Err(err(format!("onlyRole({name}): no such role declared")));
                }
            }
            let has = Node::Call {
                func: "hasRole".into(),
                args: vec![r, ident(CALLER)],
            };
            desugar(&has, schema).map(Some)
        }
    }
}

/// An action's own guard, parsed and desugared (no access conjunct).
pub fn action_guard(schema: &Schema, action: &Action) -> Result<Option<Node>, AclError> {
    match guard::compile(&action.guard) {
        Ok(None) => Ok(None),
        Ok(Some(n)) => desugar(&n, schema).map(Some),
        Err(e) => Err(err(format!("guard of {}: {e}", action.id))),
    }
}

/// The whole condition for firing an action: its access conjunct, then its
/// guard, joined by `&&`. Backends that print one expression use this;
/// a validator that reports `unauthorized` apart from `guard_false` checks
/// [`access_guard`] and [`action_guard`] in turn.
pub fn effective_guard(schema: &Schema, action: &Action) -> Result<Option<Node>, AclError> {
    Ok(
        match (access_guard(schema, action)?, action_guard(schema, action)?) {
            (None, g) | (g, None) => g,
            (Some(a), Some(g)) => Some(and(a, g)),
        },
    )
}

/// The ACL rule kinds a guard clause can state, in the order a clause
/// that states several is classified by (the first wins): the pflow
/// ontology's vocabulary (ontology-pflow-xyz `docs/contract-manifest.md`).
pub const CLAUSE_RULES: [&str; 5] = ["role", "owner", "operator", "allowance", "caller"];

/// The ACL rule a guard clause states, if it checks the caller, read off
/// the clause mechanically: `role` (`hasRole(.., caller)`), `owner`
/// (`caller` compared with a scalar place, OZ `Ownable`), `operator` (a map
/// whose name holds `operator` or `approv` with the caller as its last
/// key: `operatorApprovals[owner][caller]`), `allowance` (a map whose name
/// holds `allowance` with the caller as its last key, the spender:
/// `allowances[from][caller]`), or `caller` (the caller compared with any
/// other value: `owners[tokenId] == caller`). When a clause states
/// several, the first of [`CLAUSE_RULES`] wins. A map read with the caller
/// as any other key is state, not a permission: a balance
/// (`balances[caller] >= value`) or the caller's own allowance to someone
/// (`allowances[caller][spender]`) states no rule. Returns the rule and
/// the places it reads as access-control state (the owner place, the
/// operator map).
pub fn clause_rule(clause: &Node, schema: &Schema) -> Option<(&'static str, Vec<String>)> {
    use std::collections::BTreeSet;
    let is_state = |n: &str| schema.states.iter().any(|s| s.id == n);
    let is_caller = |n: &Node| matches!(n, Node::Identifier(x) if x == CALLER);
    let mut kinds = BTreeSet::new();
    let mut places = BTreeSet::new();
    // The inner links of index chains (`m[a]` in `m[a][b]`): a key there
    // is not the chain's last key.
    let mut inner: BTreeSet<*const Node> = BTreeSet::new();
    clause.walk(&mut |n| match n {
        Node::Call { func, args } if func == "hasRole" => {
            if args.iter().any(is_caller) {
                kinds.insert(0usize);
            }
        }
        Node::Binary { op, left, right } if op == "==" || op == "!=" => {
            for (a, b) in [(left, right), (right, left)] {
                if is_caller(a) {
                    match b.as_ref() {
                        Node::Identifier(p) if is_state(p) => {
                            kinds.insert(1);
                            places.insert(p.clone());
                        }
                        _ => {
                            kinds.insert(4);
                        }
                    }
                }
            }
        }
        Node::Index { object, index } => {
            if matches!(object.as_ref(), Node::Index { .. }) {
                inner.insert(object.as_ref() as *const Node);
            }
            if !is_caller(index) || inner.contains(&(n as *const Node)) {
                return;
            }
            if let Some(root) = n.root_identifier() {
                let r = root.to_ascii_lowercase();
                if r.contains("allowance") {
                    kinds.insert(3);
                } else if r.contains("operator") || r.contains("approv") {
                    kinds.insert(2);
                    places.insert(root.to_string());
                }
            }
        }
        _ => {}
    });
    let k = kinds.into_iter().next()?;
    Some((CLAUSE_RULES[k], places.into_iter().collect()))
}

/// An ACL rule stated by a guard clause ([`clause_rule`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClauseRule {
    /// The clause, 1-based among the guard's top-level `&&` conjuncts as
    /// written (`Node::conjuncts`).
    pub index: usize,
    /// One of [`CLAUSE_RULES`].
    pub rule: &'static str,
    /// The places it reads as access-control state.
    pub places: Vec<String>,
}

/// The ACL rules an action's guard clauses state, in clause order. The
/// guard as written (not desugared, no access conjunct: an access
/// modifier is an ACL rule of its own).
pub fn clause_rules(schema: &Schema, action: &Action) -> Vec<ClauseRule> {
    let Ok(Some(g)) = guard::compile(&action.guard) else {
        return Vec::new();
    };
    g.conjuncts()
        .into_iter()
        .enumerate()
        .filter_map(|(i, c)| {
            clause_rule(c, schema).map(|(rule, places)| ClauseRule {
                index: i + 1,
                rule,
                places,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::{Role, State};

    fn schema() -> Schema {
        let mut s = Schema::new("t");
        s.add_state(State {
            id: OWNER.into(),
            typ: "address".into(),
            ..Default::default()
        });
        s.add_state(State {
            id: ROLES.into(),
            typ: ROLES_TYPE.into(),
            ..Default::default()
        });
        s.add_state(State {
            id: ROLE_ADMIN.into(),
            typ: ROLE_ADMIN_TYPE.into(),
            ..Default::default()
        });
        s.roles.push(Role {
            name: "MINTER_ROLE".into(),
            id: "0x9f2df0fed2c77648de5860a4cc508cd0818c85b8b8a1ab4ceeef8d981c8956a6".into(),
            admin: String::new(),
        });
        s
    }

    fn act(access: &str, guard: &str) -> Action {
        Action {
            id: "a".into(),
            access: access.into(),
            guard: guard.into(),
            ..Default::default()
        }
    }

    #[test]
    fn modifiers_desugar() {
        let s = schema();
        let g = effective_guard(&s, &act("onlyOwner", "to != address(0)")).unwrap();
        assert_eq!(
            g.unwrap().to_string(),
            "((caller == owner) && (to != address(0)))"
        );
        let g = access_guard(&s, &act("onlyRole(MINTER_ROLE)", "")).unwrap();
        assert_eq!(
            g.unwrap().to_string(),
            "roles[\"0x9f2df0fed2c77648de5860a4cc508cd0818c85b8b8a1ab4ceeef8d981c8956a6\"][caller]"
        );
        let g = access_guard(&s, &act("onlyRole(getRoleAdmin(role))", "")).unwrap();
        assert_eq!(g.unwrap().to_string(), "roles[roleAdmin[role]][caller]");
        let g = action_guard(&s, &act("", "!hasRole(role, account)")).unwrap();
        assert_eq!(g.unwrap().to_string(), "(!roles[role][account])");
    }

    #[test]
    fn clause_rules_are_read_off_the_clause() {
        let s = schema();
        let rule = |g: &str| {
            let n = guard::compile(g).unwrap().unwrap();
            clause_rule(&n, &s).map(|(r, p)| (r, p.join(",")))
        };
        assert_eq!(rule("hasRole(role, caller)"), Some(("role", "".into())));
        assert_eq!(rule("caller == owner"), Some(("owner", "owner".into())));
        assert_eq!(
            rule("allowances[from][caller] >= value"),
            Some(("allowance", "".into()))
        );
        assert_eq!(
            rule("caller == from || operatorApprovals[from][caller]"),
            Some(("operator", "operatorApprovals".into()))
        );
        assert_eq!(
            rule("owners[tokenId] == caller"),
            Some(("caller", "".into()))
        );
        // State read at the caller's key is not a permission.
        assert_eq!(rule("balances[caller] >= value"), None);
        assert_eq!(rule("current == allowances[caller][spender]"), None);
        assert_eq!(rule("to != address(0)"), None);
        let a = act("", "to != address(0) && allowances[from][caller] >= value");
        assert_eq!(
            clause_rules(&s, &a),
            vec![ClauseRule {
                index: 2,
                rule: "allowance",
                places: vec![]
            }]
        );
    }

    #[test]
    fn bad_modifiers_are_refused() {
        let s = schema();
        assert!(parse_access("onlyAdmin").is_err());
        assert!(access_guard(&s, &act("onlyRole(BURNER_ROLE)", "")).is_err());
        let bare = Schema::new("bare");
        assert!(access_guard(&bare, &act("onlyOwner", "")).is_err());
        assert!(action_guard(&bare, &act("", "hasRole(r, a)")).is_err());
    }
}
