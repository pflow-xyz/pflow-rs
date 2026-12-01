//! What one transition becomes: its ABI, the values the contract derives,
//! the bindings it computes and the checks in order.
//!
//! A transition's free names (everything its guard, arcs and event read
//! that is not a place, a role or `caller`) are the transaction's
//! arguments. Some are the standard's ABI parameters; the rest the net pins
//! with its guard (OZ `approve`'s `current == allowances[caller][spender]`,
//! ERC-4626's `shares == ...`, AccessControlEnumerable's `index`), and the
//! external function derives them from storage before it fires the net.
//! The net still checks every clause, so a derivation can only make a call
//! revert, never let a wrong firing through.
//!
//! The ABI is OpenZeppelin's (or the EIP's) where [`SIGS`] knows the
//! transition, so the contract is callable as the standard it implements;
//! otherwise the free names that cannot be derived are parameters, in
//! order of first appearance.

use std::collections::{BTreeMap, BTreeSet};

use pflow_tokenmodel::acl::{self, Access};
use pflow_tokenmodel::firing::value::{state_type, ValueType};
use pflow_tokenmodel::guard::{self, Node};
use pflow_tokenmodel::schema::{Binding, BindingSource};
use pflow_tokenmodel::{Action, Schema};

use super::expr::{disjuncts, idents};
use super::EmitError;

/// A name the transition reads, as Solidity sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Var {
    /// The net's name.
    pub net: String,
    /// The Solidity identifier (the net's, unless it is reserved or names
    /// a contract member).
    pub sol: String,
    /// The Solidity type, without a data location.
    pub ty: String,
}

impl Var {
    /// `ty name` as a parameter or local (`memory` for reference types).
    pub fn decl(&self) -> String {
        if needs_location(&self.ty) {
            format!("{} memory {}", self.ty, self.sol)
        } else {
            format!("{} {}", self.ty, self.sol)
        }
    }
}

pub fn needs_location(ty: &str) -> bool {
    ty.ends_with("[]")
        || ty == "bytes"
        || ty == "string"
        || ty.chars().next().is_some_and(|c| c.is_ascii_uppercase())
}

/// How a pinned argument is derived from the input marking.
#[derive(Debug, Clone)]
pub enum Derivation {
    /// `x == E`: the value of `E`.
    Expr(Node),
    /// Every field of a struct argument pinned: the struct built from them.
    Struct(String, Vec<(String, Node)>),
    /// `(c1 && x == E1) || (c2 && x == E2) || ...`: the first case whose
    /// conditions hold.
    Choice(Vec<(Vec<Node>, Node)>),
    /// `M[k..][x] == E` with `M` a map to addresses keyed last by an
    /// integer: `x` is where `E` sits, from the inverse index the contract
    /// keeps for `M`.
    Inverse {
        place: String,
        keys: Vec<Node>,
        value: Node,
    },
}

/// A declared `view` binding the contract computes.
#[derive(Debug, Clone)]
pub struct View {
    pub var: Var,
    /// The view function (`maxWithdraw`, `maxRedeem`, `vestedPayout`).
    pub func: String,
    /// Its arguments, as net names.
    pub args: Vec<String>,
}

/// A declared `callback` binding: the receiver hook's answer.
#[derive(Debug, Clone)]
pub struct Callback {
    pub var: Var,
    /// The called account (a net name).
    pub recv: String,
    pub iface: String,
    pub method: String,
    /// The hook's arguments as written in the binding's `call`.
    pub args: Vec<String>,
    /// An account without code accepts (ERC-721/1155); otherwise it must be
    /// a contract that answers (ERC-1363).
    pub eoa_accepts: bool,
}

/// One clause of the guard as written (1-based), and what a failure
/// reverts with.
#[derive(Debug, Clone)]
pub struct Clause {
    pub index: usize,
    pub node: Node,
    /// Reads a callback binding: checked after the effect, when the hook
    /// has answered (OZ calls receiver hooks after the state change).
    pub deferred: bool,
    /// The revert when no custom error is mapped, as Solidity
    /// (`PflowGuardFalse(2)`).
    pub error: String,
    /// The custom error the net maps the clause to
    /// ([`pflow_tokenmodel::schema::Action::errors`]): OpenZeppelin's, with
    /// its arguments as guard expressions.
    pub oz: Option<pflow_tokenmodel::schema::ClauseError>,
}

#[derive(Debug, Clone)]
pub struct ActionPlan {
    pub action: String,
    /// The standard transition this is (`safeTransferFrom` for Combined's
    /// `tokenSafeTransferFrom`) and the place prefix (`token`).
    pub base: String,
    pub prefix: String,
    /// The external function's parameters, in ABI order.
    pub abi: Vec<Var>,
    /// ABI parameters that are not net names (`data`, `v`, `r`, `s`,
    /// `proof`).
    pub extras: BTreeSet<String>,
    /// `(type, net name or literal)` the external function returns.
    pub returns: Option<(String, String)>,
    /// What the external function derives, in order.
    pub derived: Vec<(Var, Derivation)>,
    /// The internal firing's arguments after `caller`.
    pub net_params: Vec<Var>,
    pub clock: Option<Var>,
    pub views: Vec<View>,
    pub callbacks: Vec<Callback>,
    /// The `signature` binding (ERC-2612 permit).
    pub signature: Option<Var>,
    /// The `verifier` binding.
    pub verifier: Option<Var>,
    pub clauses: Vec<Clause>,
    pub access: Access,
    /// Every free name's Solidity type.
    pub types: BTreeMap<String, String>,
}

/// A standard function signature: base name, parameters (`name` or
/// `name:type` for one the net does not type, or types differently), and
/// what it returns (`type`, value).
pub struct Sig {
    pub base: &'static str,
    pub params: &'static str,
    pub returns: Option<(&'static str, &'static str)>,
}

const fn sig(base: &'static str, params: &'static str) -> Sig {
    Sig {
        base,
        params,
        returns: None,
    }
}

const fn sig_r(base: &'static str, params: &'static str, ty: &'static str, v: &'static str) -> Sig {
    Sig {
        base,
        params,
        returns: Some((ty, v)),
    }
}

/// OpenZeppelin 5.x / EIP signatures, first match wins. A signature fits a
/// transition when the transition reads each of its net parameters and can
/// derive every other free name.
pub const SIGS: &[Sig] = &[
    sig("transferOwnership", "newOwner"),
    sig("renounceOwnership", ""),
    sig("grantRole", "role account"),
    sig("revokeRole", "role account"),
    sig("renounceRole", "role callerConfirmation"),
    sig_r("transfer", "to value", "bool", "true"),
    sig_r("approve", "spender value", "bool", "true"),
    sig("approve", "to tokenId"),
    sig_r("transferFrom", "from to value", "bool", "true"),
    sig("transferFrom", "from to tokenId"),
    sig("safeTransferFrom", "from to tokenId data:bytes"),
    sig("safeTransferFrom", "from to id value data:bytes"),
    sig("safeBatchTransferFrom", "from to ids values data:bytes"),
    sig("setApprovalForAll", "operator approved"),
    sig("mint", "to amount"),
    sig("mint", "to id value data:bytes"),
    sig_r("mint", "shares receiver", "uint256", "assets"),
    sig("mintBatch", "to ids values data:bytes"),
    sig("burn", "value"),
    sig("burn", "tokenId"),
    sig("burn", "account id value"),
    sig("burnBatch", "account ids values"),
    sig("safeMint", "to tokenId"),
    sig("safeMint", "to tokenId lock"),
    sig(
        "permit",
        "owner spender value deadline v:uint8 r:bytes32 s:bytes32",
    ),
    sig_r("transferAndCall", "to value data:bytes", "bool", "true"),
    sig_r(
        "transferFromAndCall",
        "from to value data:bytes",
        "bool",
        "true",
    ),
    sig_r("approveAndCall", "spender value data:bytes", "bool", "true"),
    sig_r("deposit", "assets receiver", "uint256", "shares"),
    sig_r(
        "withdraw",
        "assets receiver shareOwner",
        "uint256",
        "shares",
    ),
    sig_r("redeem", "shares receiver shareOwner", "uint256", "assets"),
    sig("harvest", "assets"),
    sig("fundAssets", "to assets"),
    sig("setUser", "tokenId user expires:uint64"),
    sig("create", "beneficiary total schedule"),
    sig("claim", "tokenId"),
    sig("revoke", "tokenId"),
    sig("fundPayout", "to amount"),
    sig("createPoll", ""),
    sig("closePoll", ""),
    sig("registerVoter", "commitment weight"),
    sig("castVote", "nullifier choice weight proof:bytes"),
];

/// Names Solidity reserves or that read as something else in 0.8.
const RESERVED: &[&str] = &[
    "now",
    "after",
    "alias",
    "apply",
    "auto",
    "byte",
    "case",
    "copyof",
    "default",
    "define",
    "final",
    "implements",
    "in",
    "inline",
    "let",
    "macro",
    "match",
    "mutable",
    "null",
    "of",
    "partial",
    "promise",
    "reference",
    "relocatable",
    "sealed",
    "sizeof",
    "static",
    "supports",
    "switch",
    "typedef",
    "typeof",
    "var",
    "days",
    "weeks",
    "hours",
    "minutes",
    "seconds",
    "wei",
    "gwei",
    "ether",
    "years",
    "this",
    "super",
    "msg",
    "block",
    "tx",
    "emit",
    "event",
    "error",
    "revert",
    "assert",
    "require",
    "function",
    "contract",
    "struct",
    "mapping",
    "address",
    "bool",
    "string",
    "bytes",
    "return",
    "returns",
    "delete",
    "new",
    "type",
    "constant",
    "immutable",
    "memory",
    "storage",
    "calldata",
    "public",
    "private",
    "internal",
    "external",
    "pure",
    "view",
    "payable",
    "virtual",
    "override",
    "abstract",
    "interface",
    "library",
    "modifier",
    "enum",
    "using",
    "import",
    "pragma",
    "is",
    "if",
    "else",
    "for",
    "while",
    "do",
    "break",
    "continue",
    "try",
    "catch",
    "unchecked",
    "assembly",
    "anonymous",
    "indexed",
    "selfdestruct",
    "gasleft",
    "keccak256",
    "sha256",
    "ecrecover",
    "abi",
    "true",
    "false",
];

/// The standard transition an action id names: Combined's
/// `tokenSafeTransferFrom` is `safeTransferFrom` over the `token*` places.
pub fn split_prefix(schema: &Schema, id: &str) -> (String, String) {
    let Some(i) = id.find(|c: char| c.is_ascii_uppercase()) else {
        return (String::new(), id.to_string());
    };
    let (p, rest) = id.split_at(i);
    let base = lower_first(rest);
    let known = SIGS.iter().any(|s| s.base == base);
    let prefixed = schema.states.iter().any(|s| {
        s.id.len() > p.len()
            && s.id.starts_with(p)
            && s.id[p.len()..].starts_with(|c: char| c.is_ascii_uppercase())
    });
    if known && prefixed && p.chars().all(|c| c.is_ascii_lowercase()) {
        (p.to_string(), base)
    } else {
        (String::new(), id.to_string())
    }
}

pub fn lower_first(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_ascii_lowercase().to_string() + c.as_str(),
        None => String::new(),
    }
}

pub fn upper_first(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_ascii_uppercase().to_string() + c.as_str(),
        None => String::new(),
    }
}

/// A place under the action's prefix (`balances` -> `vaultBalances`).
pub fn prefixed(prefix: &str, place: &str) -> String {
    if prefix.is_empty() {
        place.to_string()
    } else {
        format!("{prefix}{}", upper_first(place))
    }
}

/// The Solidity type of a schema scalar type.
pub fn sol_scalar(t: &str) -> String {
    match t {
        "" | "int" | "uint" | "int256" => "uint256".into(),
        t => t.into(),
    }
}

/// The Solidity type of a place.
pub fn sol_place_type(t: &ValueType) -> String {
    match t {
        ValueType::Scalar(s) => sol_scalar(s),
        ValueType::Map { key, elem } => {
            format!("mapping({} => {})", sol_scalar(key), sol_place_type(elem))
        }
    }
}

/// The map key types of a place, outermost first, and its leaf type.
pub fn keys_and_leaf(t: &ValueType) -> (Vec<String>, String) {
    let mut keys = Vec::new();
    let mut t = t;
    while let ValueType::Map { key, elem } = t {
        keys.push(sol_scalar(key));
        t = elem;
    }
    (keys, sol_scalar(t.leaf()))
}

pub struct Ctx<'a> {
    pub schema: &'a Schema,
    /// Contract-level names a local must not shadow.
    pub members: &'a BTreeSet<String>,
}

impl Ctx<'_> {
    pub fn is_state(&self, n: &str) -> bool {
        self.schema.state_by_id(n).is_some()
    }

    pub fn is_role(&self, n: &str) -> bool {
        self.schema.role_by_name(n).is_some()
    }

    pub fn sol_name(&self, n: &str) -> String {
        Self::mangle(n, self.members)
    }

    pub fn mangle(n: &str, members: &BTreeSet<String>) -> String {
        if RESERVED.contains(&n) || members.contains(n) {
            format!("{n}_")
        } else {
            n.to_string()
        }
    }

    fn type_of(&self, n: &Node, types: &BTreeMap<String, String>) -> Option<String> {
        let vt = |n: &Node| -> Option<ValueType> {
            fn go(c: &Ctx, n: &Node) -> Option<ValueType> {
                match n {
                    Node::Identifier(s) => c.schema.state_by_id(s).map(state_type),
                    Node::Index { object, .. } => match go(c, object)? {
                        ValueType::Map { elem, .. } => Some(*elem),
                        _ => None,
                    },
                    _ => None,
                }
            }
            go(self, n)
        };
        match n {
            Node::Identifier(s) if self.is_role(s) => Some("bytes32".into()),
            Node::Identifier(s) if !self.is_state(s) => types.get(s).cloned(),
            Node::Identifier(_) | Node::Index { .. } => match vt(n)? {
                ValueType::Scalar(s) => Some(sol_scalar(&s)),
                _ => None,
            },
            Node::Field { object, field } => {
                let st = self.type_of(object, types)?;
                self.schema
                    .struct_type(&st)?
                    .fields
                    .iter()
                    .find(|f| &f.name == field)
                    .map(|f| sol_scalar(&f.typ))
            }
            Node::Call { func, .. } => match func.as_str() {
                "address" => Some("address".into()),
                "getRoleAdmin" => Some("bytes32".into()),
                "hasRole" => Some("bool".into()),
                "len" => Some("uint256".into()),
                _ => None,
            },
            Node::Number(_) => Some("uint256".into()),
            Node::Bool(_) => Some("bool".into()),
            n if super::expr::is_arith(n) => Some("uint256".into()),
            _ => None,
        }
    }

    /// Whether an arc of `action` moves a value: an output arc, or an input
    /// arc from a numeric place (an input arc clears any other place).
    pub fn carries_value(&self, arc: &pflow_tokenmodel::Arc, action: &str) -> bool {
        let place = if arc.source == action {
            &arc.target
        } else {
            &arc.source
        };
        let Some(st) = self.schema.state_by_id(place) else {
            return false;
        };
        if st.is_token() {
            return false;
        }
        arc.source == action
            || pflow_tokenmodel::firing::value::class_of(self.schema, state_type(st).leaf())
                .is_numeric()
    }

    /// The value an arc carries, as a net name or literal: firing's
    /// `arc_value_name`, with `isApproved` used when the transition reads it.
    pub fn arc_value(&self, arc: &pflow_tokenmodel::Arc, free: &BTreeSet<String>) -> String {
        if !arc.value.is_empty() {
            return arc.value.clone();
        }
        let place = self
            .schema
            .state_by_id(&arc.target)
            .or_else(|| self.schema.state_by_id(&arc.source));
        let leaf = place
            .map(|st| state_type(st).leaf().to_string())
            .unwrap_or_default();
        match leaf.as_str() {
            "address" => "to".into(),
            "bool" if free.contains("isApproved") => "isApproved".into(),
            "bool" => "true".into(),
            _ => "amount".into(),
        }
    }
}

fn is_literal(v: &str) -> bool {
    v == "true" || v == "false" || v.parse::<i64>().is_ok()
}

/// Plans one action.
pub fn plan(ctx: &Ctx, action: &Action) -> Result<ActionPlan, EmitError> {
    let schema = ctx.schema;
    let err = |m: String| EmitError::Action {
        action: action.id.clone(),
        message: m,
    };
    let (prefix, base) = split_prefix(schema, &action.id);
    let guard_ast =
        guard::compile(&action.guard).map_err(|e| err(format!("guard: {}", e.message)))?;
    let access = acl::parse_access(&action.access).map_err(|e| err(e.to_string()))?;
    let declared: BTreeMap<&str, &Binding> = action
        .bindings
        .iter()
        .map(|b| (b.name.as_str(), b))
        .collect();

    // Every free name, in first-appearance order: arcs, guard, event.
    let mut order: Vec<String> = Vec::new();
    let push = |n: &str, order: &mut Vec<String>| {
        if !order.iter().any(|o| o == n) {
            order.push(n.to_string());
        }
    };
    let arcs: Vec<&pflow_tokenmodel::Arc> = schema
        .arcs
        .iter()
        .filter(|a| a.source == action.id || a.target == action.id)
        .collect();
    let guard_names: Vec<String> = guard_ast.as_ref().map(idents).unwrap_or_default();
    let mut ev_names = Vec::new();
    let mut ev_nodes: BTreeMap<String, Node> = BTreeMap::new();
    if let Some(eb) = &action.event_bindings {
        let mut keys: Vec<&String> = eb.keys().collect();
        keys.sort();
        for k in keys {
            let n = guard::parse(&eb[k])
                .map_err(|e| err(format!("event binding {k}: {}", e.message)))?;
            ev_names.extend(idents(&n));
            ev_nodes.insert(k.clone(), n);
        }
    }
    let pre_free: BTreeSet<String> = guard_names.iter().chain(ev_names.iter()).cloned().collect();
    for a in &arcs {
        for k in &a.keys {
            push(k, &mut order);
        }
        if ctx.carries_value(a, &action.id) {
            let v = ctx.arc_value(a, &pre_free);
            if !is_literal(&v) {
                push(&v, &mut order);
            }
        }
    }
    for n in guard_names.iter().chain(ev_names.iter()) {
        push(n, &mut order);
    }
    let free: Vec<String> = order
        .into_iter()
        .filter(|n| {
            !ctx.is_state(n)
                && !ctx.is_role(n)
                && n != "caller"
                && !declared.contains_key(n.as_str())
        })
        .collect();
    let free_set: BTreeSet<String> = free.iter().cloned().collect();

    // Types.
    let arrays: BTreeSet<String> = {
        let mut s = BTreeSet::new();
        if let Some(g) = &guard_ast {
            g.walk(&mut |n| {
                if let Node::Call { func, args } = n {
                    if func == "len" {
                        if let Some(Node::Identifier(x)) = args.first() {
                            s.insert(x.clone());
                        }
                    }
                }
            });
        }
        s
    };
    let mut types: BTreeMap<String, String> = BTreeMap::new();
    for a in &arcs {
        let place = if ctx.is_state(&a.source) {
            &a.source
        } else {
            &a.target
        };
        let Some(st) = schema.state_by_id(place) else {
            continue;
        };
        if st.is_token() {
            continue;
        }
        let (keys, leaf) = keys_and_leaf(&state_type(st));
        for (i, k) in a.keys.iter().enumerate() {
            if let Some(kt) = keys.get(i) {
                let t = if arrays.contains(k) {
                    format!("{kt}[]")
                } else {
                    kt.clone()
                };
                types.entry(k.clone()).or_insert(t);
            }
        }
        let v = ctx.arc_value(a, &free_set);
        if ctx.carries_value(a, &action.id) && !is_literal(&v) {
            let t = if arrays.contains(&v) {
                format!("{leaf}[]")
            } else {
                leaf.clone()
            };
            types.entry(v).or_insert(t);
        }
    }
    for b in &action.bindings {
        types.insert(b.name.clone(), sol_scalar(&b.typ));
    }
    for n in &arrays {
        types.entry(n.clone()).or_insert_with(|| "uint256[]".into());
    }
    if let Some(g) = &guard_ast {
        for _ in 0..2 {
            let mut found: Vec<(String, String)> = Vec::new();
            g.walk(&mut |n| match n {
                Node::Binary { op, left, right } if op == "==" || op == "!=" => {
                    for (a, b) in [(left, right), (right, left)] {
                        if let Node::Identifier(x) = a.as_ref() {
                            if free_set.contains(x) {
                                if let Some(t) = ctx.type_of(b, &types) {
                                    found.push((x.clone(), t));
                                }
                            }
                        }
                    }
                }
                Node::Call { func, args } if func == "hasRole" && args.len() == 2 => {
                    if let Node::Identifier(r) = &args[0] {
                        found.push((r.clone(), "bytes32".into()));
                    }
                    if let Node::Identifier(a) = &args[1] {
                        found.push((a.clone(), "address".into()));
                    }
                }
                Node::Call { func, args } if func == "getRoleAdmin" && args.len() == 1 => {
                    if let Node::Identifier(r) = &args[0] {
                        found.push((r.clone(), "bytes32".into()));
                    }
                }
                Node::Index { object, index } => {
                    if let Node::Identifier(x) = index.as_ref() {
                        let vt = {
                            fn go(c: &Ctx, n: &Node) -> Option<ValueType> {
                                match n {
                                    Node::Identifier(s) => c.schema.state_by_id(s).map(state_type),
                                    Node::Index { object, .. } => match go(c, object)? {
                                        ValueType::Map { elem, .. } => Some(*elem),
                                        _ => None,
                                    },
                                    _ => None,
                                }
                            }
                            go(ctx, object)
                        };
                        if let Some(ValueType::Map { key, .. }) = vt {
                            found.push((x.clone(), sol_scalar(&key)));
                        }
                    }
                }
                Node::Field { object, field } => {
                    if let Node::Identifier(x) = object.as_ref() {
                        if let Some(t) = schema
                            .types
                            .iter()
                            .find(|t| t.fields.iter().any(|f| &f.name == field))
                        {
                            found.push((x.clone(), t.name.clone()));
                        }
                    }
                }
                _ => {}
            });
            for (x, t) in found {
                if free_set.contains(&x) {
                    types.entry(x).or_insert(t);
                }
            }
        }
    }
    if let (Some(eb), Some(ev)) = (&action.event_bindings, schema.event_by_id(&action.event_id)) {
        for p in &ev.parameters {
            if let Some(Ok(Node::Identifier(x))) = eb.get(&p.name).map(|s| guard::parse(s)) {
                if free_set.contains(&x) {
                    types.entry(x).or_insert_with(|| sol_scalar(&p.typ));
                }
            }
        }
    }
    for n in &free {
        types.entry(n.clone()).or_insert_with(|| "uint256".into());
    }

    let var = |n: &str, types: &BTreeMap<String, String>| Var {
        net: n.to_string(),
        sol: ctx.sol_name(n),
        ty: types.get(n).cloned().unwrap_or_else(|| "uint256".into()),
    };

    // Declared bindings.
    let mut clock = None;
    let mut views = Vec::new();
    let mut callbacks = Vec::new();
    let mut signature = None;
    let mut verifier = None;
    for b in &action.bindings {
        let v = var(&b.name, &types);
        match b.source {
            BindingSource::Clock => {
                if !b.call.trim().starts_with("block.timestamp") {
                    return Err(err(format!(
                        "clock binding {} is {:?}, not block.timestamp",
                        b.name, b.call
                    )));
                }
                clock = Some(v)
            }
            BindingSource::View => views.push(parse_view(&b.call, v).map_err(err)?),
            BindingSource::Callback => callbacks.push(parse_callback(&b.call, v).map_err(err)?),
            BindingSource::Signature => {
                if !b
                    .call
                    .contains("Permit(owner, spender, value, nonces[owner], deadline)")
                {
                    return Err(err(format!(
                        "signature binding {}: only the ERC-2612 Permit digest is known, not {:?}",
                        b.name, b.call
                    )));
                }
                signature = Some(v)
            }
            BindingSource::Verifier => {
                if !b.call.contains("Groth16") {
                    return Err(err(format!(
                        "verifier binding {}: only a Groth16 verifier is known, not {:?}",
                        b.name, b.call
                    )));
                }
                verifier = Some(v)
            }
        }
    }

    // Clauses.
    let cb_names: BTreeSet<&str> = callbacks.iter().map(|c| c.var.net.as_str()).collect();
    let mut clauses = Vec::new();
    if let Some(g) = &guard_ast {
        for (i, c) in g.conjuncts().into_iter().enumerate() {
            let names = idents(c);
            let deferred = names.iter().any(|n| cb_names.contains(n.as_str()));
            if deferred && names.iter().any(|n| !cb_names.contains(n.as_str())) {
                return Err(err(format!(
                    "clause {} reads a callback binding and the marking: the hook answers after the effect",
                    i + 1
                )));
            }
            let oz = action.errors.iter().find(|e| e.clause == i + 1).cloned();
            if let Some(e) = &oz {
                if !schema.errors.iter().any(|d| d.id == e.error) {
                    return Err(err(format!(
                        "clause {} maps undeclared error {}",
                        i + 1,
                        e.error
                    )));
                }
            }
            clauses.push(Clause {
                index: i + 1,
                node: c.clone(),
                deferred,
                error: format!("PflowGuardFalse({})", i + 1),
                oz,
            });
        }
    }

    // The ABI: the first standard signature that fits, else the fallback.
    let conjuncts: Vec<Node> = clauses
        .iter()
        .filter(|c| !c.deferred)
        .map(|c| c.node.clone())
        .collect();
    let computed: BTreeSet<String> = action
        .bindings
        .iter()
        .filter(|b| b.source != BindingSource::Callback)
        .map(|b| b.name.clone())
        .collect();
    let needs_data = callbacks.iter().any(|c| c.args.iter().any(|a| a == "data"));
    let mut chosen: Option<(
        Vec<(String, Option<String>)>,
        Option<(String, String)>,
        Vec<(String, Derivation)>,
    )> = None;
    for s in SIGS.iter().filter(|s| s.base == base) {
        let params: Vec<(String, Option<String>)> = s
            .params
            .split_whitespace()
            .map(|p| match p.split_once(':') {
                Some((n, t)) => (n.to_string(), Some(t.to_string())),
                None => (p.to_string(), None),
            })
            .collect();
        let specials: BTreeSet<&str> = ["data", "v", "r", "s", "proof"].into();
        let ok_specials = params.iter().all(|(n, _)| match n.as_str() {
            "data" => needs_data,
            "v" | "r" | "s" => signature.is_some(),
            "proof" => verifier.is_some(),
            _ => true,
        }) && (!needs_data || params.iter().any(|(n, _)| n == "data"))
            && (signature.is_none() || params.iter().any(|(n, _)| n == "v"))
            && (verifier.is_none() || params.iter().any(|(n, _)| n == "proof"));
        let net_params: Vec<&str> = params
            .iter()
            .map(|(n, _)| n.as_str())
            .filter(|n| !specials.contains(n))
            .collect();
        if !ok_specials || !net_params.iter().all(|n| free_set.contains(*n)) {
            continue;
        }
        let avail: BTreeSet<String> = net_params
            .iter()
            .map(|s| s.to_string())
            .chain(computed.iter().cloned())
            .collect();
        let (derived, left) = derive(ctx, &free, &avail, &conjuncts, &types, &net_params);
        if left.is_empty() {
            chosen = Some((
                params,
                s.returns.map(|(a, b)| (a.to_string(), b.to_string())),
                derived,
            ));
            break;
        }
    }
    let (abi_names, returns, derived) = match chosen {
        Some(c) => c,
        None => {
            let mut params: Vec<String> = Vec::new();
            loop {
                let avail: BTreeSet<String> = params
                    .iter()
                    .cloned()
                    .chain(computed.iter().cloned())
                    .collect();
                let pr: Vec<&str> = params.iter().map(String::as_str).collect();
                let (derived, left) = derive(ctx, &free, &avail, &conjuncts, &types, &pr);
                match left.first() {
                    None => {
                        let mut p: Vec<(String, Option<String>)> =
                            params.into_iter().map(|n| (n, None)).collect();
                        if needs_data {
                            p.push(("data".into(), Some("bytes".into())));
                        }
                        if signature.is_some() {
                            for (n, t) in [("v", "uint8"), ("r", "bytes32"), ("s", "bytes32")] {
                                p.push((n.into(), Some(t.into())));
                            }
                        }
                        if verifier.is_some() {
                            p.push(("proof".into(), Some("bytes".into())));
                        }
                        break (p, None, derived);
                    }
                    Some(x) => params.push(x.clone()),
                }
            }
        }
    };
    let mut extras = BTreeSet::new();
    let mut abi = Vec::new();
    for (n, t) in &abi_names {
        if let Some(t) = t {
            if !free_set.contains(n) {
                extras.insert(n.clone());
            }
            types.insert(n.clone(), t.clone());
        }
        abi.push(var(n, &types));
    }
    let derived: Vec<(Var, Derivation)> = derived
        .into_iter()
        .map(|(n, d)| (var(&n, &types), d))
        .collect();
    let mut net_params: Vec<Var> = abi
        .iter()
        .filter(|v| !extras.contains(&v.net))
        .cloned()
        .collect();
    net_params.extend(derived.iter().map(|(v, _)| v.clone()));
    net_params.extend(signature.iter().cloned());
    net_params.extend(verifier.iter().cloned());

    Ok(ActionPlan {
        action: action.id.clone(),
        base,
        prefix,
        abi,
        extras,
        returns,
        derived,
        net_params,
        clock,
        views,
        callbacks,
        signature,
        verifier,
        clauses,
        access,
        types,
    })
}

/// Derives what it can of `free` (excluding the parameters), to a
/// fixpoint; returns the derivations in order and what is left.
fn derive(
    ctx: &Ctx,
    free: &[String],
    avail: &BTreeSet<String>,
    conjuncts: &[Node],
    types: &BTreeMap<String, String>,
    params: &[&str],
) -> (Vec<(String, Derivation)>, Vec<String>) {
    let mut avail = avail.clone();
    let mut done: Vec<(String, Derivation)> = Vec::new();
    let mut left: Vec<String> = free
        .iter()
        .filter(|n| !params.contains(&n.as_str()))
        .cloned()
        .collect();
    loop {
        let mut progress = false;
        let mut i = 0;
        while i < left.len() {
            let x = left[i].clone();
            if let Some(d) = derive_one(ctx, &x, &avail, conjuncts, types) {
                avail.insert(x.clone());
                done.push((x, d));
                left.remove(i);
                progress = true;
            } else {
                i += 1;
            }
        }
        if !progress {
            return (done, left);
        }
    }
}

fn derive_one(
    ctx: &Ctx,
    x: &str,
    avail: &BTreeSet<String>,
    conjuncts: &[Node],
    types: &BTreeMap<String, String>,
) -> Option<Derivation> {
    let known = |n: &Node| {
        idents(n)
            .iter()
            .all(|i| i == "caller" || ctx.is_state(i) || ctx.is_role(i) || avail.contains(i))
    };
    let reads_state = |n: &Node| {
        idents(n).iter().any(|i| {
            ctx.is_state(i)
                || (avail.contains(i)
                    && ctx
                        .schema
                        .actions
                        .iter()
                        .any(|a| a.bindings.iter().any(|b| &b.name == i)))
        })
    };
    let is_x = |n: &Node| matches!(n, Node::Identifier(i) if i == x);
    let eq_sides = |c: &Node| -> Option<(Node, Node)> {
        match c {
            Node::Binary { op, left, right } if op == "==" => Some((*left.clone(), *right.clone())),
            _ => None,
        }
    };
    // (a) x == E.
    for c in conjuncts {
        if let Some((l, r)) = eq_sides(c) {
            for (a, e) in [(&l, &r), (&r, &l)] {
                if is_x(a) && !idents(e).iter().any(|i| i == x) && known(e) && reads_state(e) {
                    return Some(Derivation::Expr(e.clone()));
                }
            }
        }
    }
    // (d) M[k..][x] == E.
    for c in conjuncts {
        if let Some((l, r)) = eq_sides(c) {
            for (a, e) in [(&l, &r), (&r, &l)] {
                if let Node::Index { object, index } = a {
                    if is_x(index) && known(e) && known(object) {
                        let mut keys = Vec::new();
                        let mut o = object.as_ref();
                        while let Node::Index { object, index } = o {
                            keys.insert(0, *index.clone());
                            o = object;
                        }
                        if let Node::Identifier(m) = o {
                            if let Some(st) = ctx.schema.state_by_id(m) {
                                let (kt, leaf) = keys_and_leaf(&state_type(st));
                                if leaf == "address"
                                    && !keys.is_empty()
                                    && kt.len() == keys.len() + 1
                                    && kt.last().is_some_and(|k| k.starts_with("uint"))
                                {
                                    return Some(Derivation::Inverse {
                                        place: m.clone(),
                                        keys,
                                        value: e.clone(),
                                    });
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    // (c) a disjunction of cases, each pinning x.
    for c in conjuncts {
        let ds = disjuncts(c);
        if ds.len() < 2 {
            continue;
        }
        let mut cases = Vec::new();
        'case: for d in &ds {
            let mut value = None;
            let mut conds = Vec::new();
            for part in d.conjuncts() {
                match eq_sides(part) {
                    Some((l, r)) if is_x(&l) && known(&r) && value.is_none() => value = Some(r),
                    Some((l, r)) if is_x(&r) && known(&l) && value.is_none() => value = Some(l),
                    _ if known(part) && !idents(part).iter().any(|i| i == x) => {
                        conds.push(part.clone())
                    }
                    _ => break 'case,
                }
            }
            match value {
                Some(v) => cases.push((conds, v)),
                None => break,
            }
        }
        if cases.len() == ds.len() {
            return Some(Derivation::Choice(cases));
        }
    }
    // (b) every field of a struct pinned.
    let st = types.get(x)?;
    let sty = ctx.schema.struct_type(st)?;
    let mut fields = Vec::new();
    'field: for f in &sty.fields {
        let is_xf = |n: &Node| matches!(n, Node::Field { object, field } if is_x(object) && field == &f.name);
        for c in conjuncts {
            if is_xf(c) {
                fields.push((f.name.clone(), Node::Bool(true)));
                continue 'field;
            }
            if let Node::Unary { op, operand } = c {
                if op == "!" && is_xf(operand) {
                    fields.push((f.name.clone(), Node::Bool(false)));
                    continue 'field;
                }
            }
            if let Some((l, r)) = eq_sides(c) {
                for (a, e) in [(&l, &r), (&r, &l)] {
                    if is_xf(a) && known(e) && !idents(e).iter().any(|i| i == x) {
                        fields.push((f.name.clone(), e.clone()));
                        continue 'field;
                    }
                }
            }
        }
        return None;
    }
    Some(Derivation::Struct(sty.name.clone(), fields))
}

fn parse_view(call: &str, var: Var) -> Result<View, String> {
    let head = call.split('=').next().unwrap_or(call).trim();
    let (func, rest) = head
        .split_once('(')
        .ok_or_else(|| format!("view binding {}: call {call:?} is not f(args)", var.net))?;
    let args_s = rest.split(')').next().unwrap_or("");
    let func = func.trim().to_string();
    if !matches!(func.as_str(), "maxWithdraw" | "maxRedeem" | "vestedPayout") {
        return Err(format!(
            "view binding {}: unknown view {func} (known: maxWithdraw, maxRedeem, vestedPayout)",
            var.net
        ));
    }
    let args = args_s
        .split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    Ok(View { var, func, args })
}

fn parse_callback(call: &str, var: Var) -> Result<Callback, String> {
    let bad = || format!("callback binding {}: unknown call {call:?}", var.net);
    let (eoa_accepts, sep) = if call.contains(".code.length == 0 ||") {
        (true, ".code.length == 0 ||")
    } else if call.contains(".code.length > 0 &&") {
        (false, ".code.length > 0 &&")
    } else {
        return Err(bad());
    };
    let (recv, rest) = call.split_once(sep).ok_or_else(bad)?;
    let rest = rest.trim();
    let (iface, rest) = rest.split_once('(').ok_or_else(bad)?;
    let (_, rest) = rest.split_once(").").ok_or_else(bad)?;
    let (method, rest) = rest.split_once('(').ok_or_else(bad)?;
    let mut depth = 1;
    let mut end = None;
    for (i, ch) in rest.char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    end = Some(i);
                    break;
                }
            }
            _ => {}
        }
    }
    let args_s = &rest[..end.ok_or_else(bad)?];
    let mut args = Vec::new();
    let mut d = 0;
    let mut cur = String::new();
    for ch in args_s.chars() {
        match ch {
            '(' => {
                d += 1;
                cur.push(ch)
            }
            ')' => {
                d -= 1;
                cur.push(ch)
            }
            ',' if d == 0 => {
                args.push(cur.trim().to_string());
                cur.clear()
            }
            _ => cur.push(ch),
        }
    }
    if !cur.trim().is_empty() {
        args.push(cur.trim().to_string());
    }
    let iface = iface.trim().to_string();
    if !matches!(
        iface.as_str(),
        "IERC721Receiver" | "IERC1155Receiver" | "IERC1363Receiver" | "IERC1363Spender"
    ) {
        return Err(bad());
    }
    Ok(Callback {
        var,
        recv: recv.trim().to_string(),
        iface,
        method: method.trim().to_string(),
        args,
        eoa_accepts,
    })
}
