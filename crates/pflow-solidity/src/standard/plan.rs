//! What each transition's function is: its parameters, the values it
//! derives from the guard, the declared bindings it computes, its access
//! check and the error each guard clause reverts with.
//!
//! **Parameters.** Where the standard cites the OpenZeppelin or EIP function
//! a transition realizes (`Standard::element_refs`), the function has that
//! signature: [`ABI`] maps the cited member (`ERC20-transfer-address-uint256-`)
//! to the net's names for its arguments. Every other free name of the
//! transition (a name the guard, an arc or the event reads that is not a
//! place, `caller` or a declared binding) is a parameter too, unless the
//! guard *pins* it.
//!
//! **Pinned names are computed, not passed.** The modelling conventions of
//! `docs/standards.md` make the client propose a value the guard then
//! checks (`current == allowances[caller][spender]`). A contract with
//! OpenZeppelin's ABI takes no such argument, so the function computes it
//! from the same expression, before the guard runs; the guard is then
//! checked as written. The pins recognised, in guard order, repeated until
//! nothing new is pinned:
//!
//! - `x == e` or `e == x`, with `e` computable;
//! - every field of a struct `x` by `x.f == e`, `x.f` or `!x.f`;
//! - a member list read backwards, `M[k][x] == e` with `M` a
//!   `map[_]map[uint*]address` (AccessControlEnumerable's slot of an
//!   account): an auxiliary index the contract keeps beside `M`;
//! - a disjunction whose every branch pins `x` (`(caller == shareOwner &&
//!   allowanceSpent == 0) || (...)`): the first branch whose other
//!   conjuncts hold.

use std::collections::{BTreeMap, BTreeSet};

use pflow_tokenmodel::acl::{self, Access};
use pflow_tokenmodel::firing::{self, eval, value::ValueType};
use pflow_tokenmodel::guard::{self, Node};
use pflow_tokenmodel::schema::{Action, BindingSource};
use pflow_tokenmodel::Schema;

use super::expr::{ident, storage, Cx, Sol, Var, E};

/// An OpenZeppelin / EIP member a transition cites, the net's names for its
/// arguments in order, and whether it returns `bool` (ERC-20's `true`).
pub const ABI: &[(&str, &[&str], bool)] = &[
    ("access#Ownable-transferOwnership-address-", &["newOwner"], false),
    ("access#Ownable-renounceOwnership--", &[], false),
    ("access#AccessControl-grantRole-bytes32-address-", &["role", "account"], false),
    ("access#AccessControl-revokeRole-bytes32-address-", &["role", "account"], false),
    ("access#AccessControl-renounceRole-bytes32-address-", &["role", "callerConfirmation"], false),
    ("token/ERC20#ERC20-transfer-address-uint256-", &["to", "value"], true),
    ("token/ERC20#ERC20-approve-address-uint256-", &["spender", "value"], true),
    ("token/ERC20#ERC20-transferFrom-address-address-uint256-", &["from", "to", "value"], true),
    ("token/ERC20#ERC20-_mint-address-uint256-", &["to", "amount"], false),
    ("token/ERC20#ERC20Burnable-burn-uint256-", &["value"], false),
    ("token/ERC721#ERC721-transferFrom-address-address-uint256-", &["from", "to", "tokenId"], false),
    ("token/ERC721#ERC721-safeTransferFrom-address-address-uint256-bytes-", &["from", "to", "tokenId", "data"], false),
    ("token/ERC721#ERC721-approve-address-uint256-", &["to", "tokenId"], false),
    ("token/ERC721#ERC721-setApprovalForAll-address-bool-", &["operator", "approved"], false),
    ("token/ERC721#ERC721-_safeMint-address-uint256-", &["to", "tokenId"], false),
    ("token/ERC721#ERC721Burnable-burn-uint256-", &["tokenId"], false),
    ("token/ERC1155#ERC1155-safeTransferFrom-address-address-uint256-uint256-bytes-", &["from", "to", "id", "value", "data"], false),
    ("token/ERC1155#ERC1155-safeBatchTransferFrom-address-address-uint256---uint256---bytes-", &["from", "to", "ids", "values", "data"], false),
    ("token/ERC1155#ERC1155-setApprovalForAll-address-bool-", &["operator", "approved"], false),
    ("token/ERC1155#ERC1155-_mint-address-uint256-uint256-bytes-", &["to", "id", "value", "data"], false),
    ("token/ERC1155#ERC1155-_mintBatch-address-uint256---uint256---bytes-", &["to", "ids", "values", "data"], false),
    ("token/ERC1155#ERC1155Burnable-burn-address-uint256-uint256-", &["account", "id", "value"], false),
    ("token/ERC1155#ERC1155Burnable-burnBatch-address-uint256---uint256---", &["account", "ids", "values"], false),
    ("token/ERC20#ERC20Permit-permit-address-address-uint256-uint256-uint8-bytes32-bytes32-", &["owner", "spender", "value", "deadline", "v", "r", "s"], false),
    ("token/ERC20#ERC4626-deposit-uint256-address-", &["assets", "receiver"], false),
    ("token/ERC20#ERC4626-mint-uint256-address-", &["shares", "receiver"], false),
    ("token/ERC20#ERC4626-withdraw-uint256-address-address-", &["assets", "receiver", "shareOwner"], false),
    ("token/ERC20#ERC4626-redeem-uint256-address-address-", &["shares", "receiver", "shareOwner"], false),
    ("eip-1363#transferandcall", &["to", "value", "data"], true),
    ("eip-1363#transferfromandcall", &["from", "to", "value", "data"], true),
    ("eip-1363#approveandcall", &["spender", "value", "data"], true),
];

/// The Solidity types an OZ API anchor's member names
/// (`transfer-address-uint256-` -> `[address, uint256]`; `uint256---` is
/// `uint256[]`).
pub fn iri_types(iri: &str) -> Option<Vec<String>> {
    let frag = iri.rsplit_once('#')?.1;
    // Contract-member-types...
    let mut parts = frag.splitn(3, '-');
    let _contract = parts.next()?;
    let _member = parts.next()?;
    let rest = parts.next()?;
    let mut out = Vec::new();
    let mut s = rest;
    while !s.is_empty() {
        if s == "-" {
            break;
        }
        let end = s.find('-').unwrap_or(s.len());
        let mut t = s[..end].to_string();
        s = &s[(end + 1).min(s.len())..];
        while let Some(r) = s.strip_prefix("--") {
            t.push_str("[]");
            s = r;
        }
        if !t.is_empty() {
            out.push(t);
        }
    }
    Some(out)
}

/// An ABI parameter of a transition's function.
#[derive(Debug, Clone, PartialEq)]
pub struct Param {
    /// The net's name (`shareOwner`), the key of a vector's binding.
    pub name: String,
    /// The Solidity identifier (`now` -> `now_`).
    pub ident: String,
    pub ty: Sol,
}

/// How a pinned value is computed.
#[derive(Debug, Clone, PartialEq)]
pub enum Pin {
    /// `x == e`.
    Eq(Node),
    /// Every field of a struct: field, then `Some(e)` for `x.f == e`, or
    /// `None` with the bool it must hold.
    Fields(Vec<(String, Result<Node, bool>)>),
    /// `M[k..][x] == e`: the slot of `e` in the member list `M[k..]`.
    Reverse {
        place: String,
        keys: Vec<Node>,
        value: Node,
    },
    /// The first branch whose conditions hold: `(conditions, e)`.
    Branches(Vec<(Vec<Node>, Node)>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Derived {
    pub name: String,
    pub ident: String,
    pub ty: Sol,
    pub pin: Pin,
}

/// A view a declared binding names, computed by the contract.
#[derive(Debug, Clone, PartialEq)]
pub enum View {
    /// OZ `maxWithdraw(owner)`: `_convertToAssets(balanceOf(owner), Floor)`.
    MaxWithdraw {
        balances: String,
        supply: String,
        assets: String,
        owner: String,
    },
    /// OZ `maxRedeem(owner)`: `balanceOf(owner)`.
    MaxRedeem { balances: String, owner: String },
    /// EIP-5725 `vestedPayout(tokenId)` at block time.
    Vested { schedules: String, token: String },
}

/// A receiver hook a callback binding names.
#[derive(Debug, Clone, PartialEq)]
pub struct Callback {
    /// The account called (`to`, `spender`).
    pub target: String,
    /// `to.code.length == 0 || ...`: an account with no code accepts.
    /// Otherwise (`to.code.length > 0 && ...`) it must be a contract.
    pub eoa_accepts: bool,
    pub interface: String,
    pub method: String,
    /// The hook's arguments, as net names (`caller`, `address(0)`, `""`).
    pub args: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum How {
    Clock,
    View(View),
    /// EIP-2612: `ecrecover` over the EIP-712 digest of
    /// `Permit(owner, spender, value, nonces[owner], deadline)`.
    Permit { nonces: String },
    Callback(Callback),
    /// A verifier contract's `verifyProof(proof, inputs)`.
    Verifier { inputs: Vec<String> },
}

/// A declared binding and how the function computes it.
#[derive(Debug, Clone, PartialEq)]
pub struct Declared {
    pub name: String,
    pub ident: String,
    pub ty: Sol,
    pub source: BindingSource,
    pub how: How,
}

/// The error a guard clause reverts with when it is the first that does
/// not hold.
#[derive(Debug, Clone, PartialEq)]
pub struct ClauseError {
    /// A declared (OpenZeppelin) error, or `PflowGuardFalse`.
    pub name: String,
    /// Its arguments, as Solidity expressions.
    pub args: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Clause {
    /// 1-based, as the element id `clause:<t>/<n>` counts.
    pub index: usize,
    /// The conjunct, desugared (`roles[r][a]` for `hasRole(r, a)`).
    pub node: Node,
    /// A bare callback binding (`receiverAccepted`): checked after the
    /// effect, when the hook has answered.
    pub deferred: Option<String>,
    pub error: ClauseError,
}

/// The access check of a transition.
#[derive(Debug, Clone, PartialEq)]
pub enum AccessCheck {
    None,
    /// OZ `onlyOwner`.
    OnlyOwner,
    /// OZ `onlyRole(role)`, with the role as a Solidity bytes32 expression.
    OnlyRole(String),
}

/// One transition's function.
#[derive(Debug, Clone)]
pub struct Plan {
    pub transition: String,
    pub function: String,
    /// The OZ / EIP signature it was given, if any.
    pub cited: Option<String>,
    pub params: Vec<Param>,
    pub derived: Vec<Derived>,
    pub declared: Vec<Declared>,
    pub access: AccessCheck,
    /// The access conjunct, desugared.
    pub access_node: Option<Node>,
    pub clauses: Vec<Clause>,
    /// The guard (or access conjunct) has no portable form: the net refuses
    /// every firing (`guard_untranslatable`), and so does the function.
    pub untranslatable: Option<String>,
    /// The guard is portable but this backend cannot compile it: a finding.
    pub unsupported: Option<String>,
    pub returns_bool: bool,
    /// Every name the guard, arcs and event can read, and its Solidity form.
    pub vars: BTreeMap<String, Var>,
}

/// The name an arc's value is read from, as `pflow_tokenmodel::firing`
/// reads it: the arc's `value`, or for a value-less arc `to` into an
/// address place, `isApproved` into a bool place when the transaction
/// carries one (else `true`), `amount` otherwise. A contract's arguments
/// are fixed, so "carries `isApproved`" is whether the transition names it
/// anywhere else (its guard, its event, another arc).
pub fn arc_value(schema: &Schema, arc: &pflow_tokenmodel::Arc) -> String {
    let t = if schema.action_by_id(&arc.source).is_some() { &arc.source } else { &arc.target };
    let mut binds = firing::Bindings::new();
    if let Some(a) = schema.action_by_id(t) {
        let named = |e: &str| {
            guard::compile(e)
                .ok()
                .flatten()
                .map(|n| idents(&n).iter().any(|i| i == "isApproved"))
                .unwrap_or(false)
        };
        let reads = named(&a.guard)
            || a.event_bindings.as_ref().map_or(false, |m| m.values().any(|e| named(e)))
            || schema.arcs.iter().any(|x| {
                (x.source == a.id || x.target == a.id)
                    && (x.value == "isApproved" || x.keys.iter().any(|k| k == "isApproved"))
            });
        if reads {
            binds.insert("isApproved".into(), serde_json::Value::Bool(true));
        }
    }
    firing::arc_value_name(schema, arc, &binds).to_string()
}

fn idents(n: &Node) -> Vec<String> {
    guard::identifiers(n)
}

fn is_place(s: &Schema, n: &str) -> bool {
    s.state_by_id(n).is_some()
}

/// The free names of a transition in first-appearance order: the event's
/// arguments, then the guard, then the arcs.
fn free_names(s: &Schema, a: &Action, guard: Option<&Node>, access: Option<&Node>) -> Vec<String> {
    let declared: BTreeSet<&str> = a.bindings.iter().map(|b| b.name.as_str()).collect();
    let mut out: Vec<String> = Vec::new();
    let push = |n: &str, out: &mut Vec<String>| {
        if n != "caller"
            && !is_place(s, n)
            && !declared.contains(n)
            && firing::arc_literal(n).is_none()
            && !out.iter().any(|o| o == n)
            && s.role_by_name(n).is_none()
        {
            out.push(n.to_string());
        }
    };
    if let (Some(ev), Some(eb)) = (s.event_by_id(&a.event_id), a.event_bindings.as_ref()) {
        for p in &ev.parameters {
            let src = eb.get(&p.name).cloned().unwrap_or_else(|| p.name.clone());
            if let Ok(Some(n)) = guard::compile(&src) {
                for i in idents(&n) {
                    push(&i, &mut out);
                }
            }
        }
    }
    for g in [access, guard].into_iter().flatten() {
        for i in idents(g) {
            push(&i, &mut out);
        }
    }
    for arc in s.arcs.iter().filter(|x| x.source == a.id || x.target == a.id) {
        let place = if arc.source == a.id { &arc.target } else { &arc.source };
        if s.state_by_id(place).map(|st| st.is_token()).unwrap_or(true) {
            continue;
        }
        for k in &arc.keys {
            push(k, &mut out);
        }
        // An input arc on an address, bool, bytes32 or struct place clears
        // it: it carries no value.
        let numeric = s
            .state_by_id(place)
            .map(|st| {
                let t = ValueType::parse(&st.typ);
                pflow_tokenmodel::firing::value::class_of(s, t.leaf()).is_numeric()
            })
            .unwrap_or(true);
        if arc.source == a.id || numeric {
            let v = arc_value(s, arc);
            push(&v, &mut out);
        }
    }
    out
}

fn sol_of_event_type(t: &str) -> Sol {
    match t {
        "address" => Sol::Address,
        "bool" => Sol::Bool,
        "bytes32" => Sol::Bytes32,
        "string" => Sol::Str,
        "bytes" => Sol::Bytes,
        t if t.ends_with("[]") => Sol::Array(Box::new(sol_of_event_type(&t[..t.len() - 2]))),
        t if t.starts_with("int") => Sol::Int,
        _ => Sol::Uint,
    }
}

pub fn sol_of_abi_type(t: &str) -> Sol {
    match t {
        "uint8" => Sol::U8,
        "bytes" => Sol::Bytes,
        other => sol_of_event_type(other),
    }
}

/// The type a name has by its usage: map keys and arc values, comparisons
/// in the guard, the event, and failing all of those its name.
fn infer_types(
    s: &Schema,
    a: &Action,
    names: &[String],
    guard: Option<&Node>,
    known: &BTreeMap<String, Sol>,
) -> BTreeMap<String, Sol> {
    let mut ty: BTreeMap<String, Sol> = known.clone();
    let free: BTreeSet<&str> = names.iter().map(String::as_str).collect();
    let mut arrays: BTreeSet<String> = BTreeSet::new();
    if let Some(g) = guard {
        g.walk(&mut |n| {
            if let Node::Call { func, args } = n {
                if func == "len" {
                    if let [Node::Identifier(x)] = args.as_slice() {
                        arrays.insert(x.clone());
                    }
                }
            }
        });
    }
    // Arcs.
    for arc in s.arcs.iter().filter(|x| x.source == a.id || x.target == a.id) {
        let place = if arc.source == a.id { &arc.target } else { &arc.source };
        let Some(st) = s.state_by_id(place) else { continue };
        if st.is_token() {
            continue;
        }
        let mut t = ValueType::parse(&st.typ);
        let wrap = |name: &str, sol: Sol| -> Sol {
            if arc.batch && (arrays.contains(name) || name.ends_with('s')) {
                Sol::Array(Box::new(sol))
            } else {
                sol
            }
        };
        for k in &arc.keys {
            let ValueType::Map { key, elem } = t.clone() else { break };
            if free.contains(k.as_str()) && !ty.contains_key(k) {
                if let Ok(sol) = Sol::of_scalar(s, &key) {
                    ty.insert(k.clone(), wrap(k, sol));
                }
            }
            t = *elem;
        }
        let v = arc_value(s, arc);
        if free.contains(v.as_str()) && !ty.contains_key(&v) {
            if let Ok(sol) = Sol::of(s, &t) {
                ty.insert(v.clone(), wrap(&v, sol));
            }
        }
    }
    // The guard, to a fixpoint.
    if let Some(g) = guard {
        for _ in 0..4 {
            let mut add: Vec<(String, Sol)> = Vec::new();
            let known_ty = |n: &Node, ty: &BTreeMap<String, Sol>| static_type(s, n, ty);
            g.walk(&mut |n| match n {
                Node::Binary { op, left, right } => {
                    let cmp = ["==", "!=", "<", "<=", ">", ">="].contains(&op.as_str());
                    let arith = ["+", "-", "*", "/", "%", "<", "<=", ">", ">="].contains(&op.as_str());
                    for (x, other) in [(left, right), (right, left)] {
                        if let Node::Identifier(name) = x.as_ref() {
                            if free.contains(name.as_str()) && !ty.contains_key(name) {
                                if cmp {
                                    if let Some(t) = known_ty(other, &ty) {
                                        add.push((name.clone(), t));
                                        continue;
                                    }
                                }
                                if arith {
                                    add.push((name.clone(), Sol::Uint));
                                }
                            }
                        }
                    }
                    if op == "&&" || op == "||" {
                        for x in [left, right] {
                            if let Node::Identifier(name) = x.as_ref() {
                                if free.contains(name.as_str()) && !ty.contains_key(name) {
                                    add.push((name.clone(), Sol::Bool));
                                }
                            }
                        }
                    }
                }
                Node::Unary { op, operand } if op == "!" => {
                    if let Node::Identifier(name) = operand.as_ref() {
                        if free.contains(name.as_str()) && !ty.contains_key(name) {
                            add.push((name.clone(), Sol::Bool));
                        }
                    }
                }
                Node::Index { object, index } => {
                    if let (Node::Identifier(name), Some(Sol::Map(k, _))) =
                        (index.as_ref(), known_ty(object, &ty))
                    {
                        if free.contains(name.as_str()) && !ty.contains_key(name) {
                            add.push((name.clone(), *k));
                        }
                    }
                }
                Node::Field { object, field } => {
                    if let Node::Identifier(name) = object.as_ref() {
                        if free.contains(name.as_str()) && !ty.contains_key(name) {
                            let hits: Vec<&str> = s
                                .types
                                .iter()
                                .filter(|t| t.fields.iter().any(|f| &f.name == field))
                                .map(|t| t.name.as_str())
                                .collect();
                            if hits.len() == 1 {
                                add.push((name.clone(), Sol::Struct(hits[0].to_string())));
                            }
                        }
                    }
                }
                _ => {}
            });
            if add.is_empty() {
                break;
            }
            for (k, v) in add {
                ty.entry(k).or_insert(v);
            }
        }
        // A guard that is a bare name, or a bare conjunct.
        for c in g.conjuncts() {
            if let Node::Identifier(name) = c {
                if free.contains(name.as_str()) {
                    ty.entry(name.clone()).or_insert(Sol::Bool);
                }
            }
        }
    }
    // The event.
    if let (Some(ev), Some(eb)) = (s.event_by_id(&a.event_id), a.event_bindings.as_ref()) {
        for p in &ev.parameters {
            let src = eb.get(&p.name).cloned().unwrap_or_else(|| p.name.clone());
            if free.contains(src.as_str()) && !ty.contains_key(&src) {
                ty.insert(src.clone(), sol_of_event_type(&p.typ));
            }
        }
    }
    for n in names {
        if !ty.contains_key(n) {
            let t = if arrays.contains(n) {
                Sol::Array(Box::new(Sol::Uint))
            } else {
                match n.as_str() {
                    "role" => Sol::Bytes32,
                    "data" | "proof" => Sol::Bytes,
                    "to" | "from" | "owner" | "spender" | "account" | "operator" | "receiver"
                    | "beneficiary" | "user" | "newOwner" | "shareOwner" | "moved"
                    | "callerConfirmation" | "buyer" => Sol::Address,
                    "approved" | "isApproved" | "revocable" | "lock" => Sol::Bool,
                    _ => Sol::Uint,
                }
            };
            ty.insert(n.clone(), t);
        }
    }
    ty
}

/// The type of an expression when the schema or the names already typed
/// say it.
fn static_type(s: &Schema, n: &Node, ty: &BTreeMap<String, Sol>) -> Option<Sol> {
    match n {
        Node::Identifier(x) if x == "caller" => Some(Sol::Address),
        Node::Identifier(x) => ty.get(x).cloned().or_else(|| {
            let st = s.state_by_id(x)?;
            if st.is_token() {
                return Some(Sol::Uint);
            }
            Sol::of(s, &ValueType::parse(&st.typ)).ok()
        }),
        Node::Index { object, .. } => match static_type(s, object, ty)? {
            Sol::Map(_, v) => Some(*v),
            _ => None,
        },
        Node::Field { object, field } => match static_type(s, object, ty)? {
            Sol::Struct(name) => {
                let st = s.struct_type(&name)?;
                let f = st.fields.iter().find(|f| &f.name == field)?;
                Sol::of_scalar(s, &f.typ).ok()
            }
            _ => None,
        },
        Node::Call { func, .. } if func == "address" => Some(Sol::Address),
        Node::Call { func, .. } if func == "len" => Some(Sol::Uint),
        Node::Number(_) => Some(Sol::Uint),
        Node::Bool(_) => Some(Sol::Bool),
        Node::Str(x) if super::expr::is_bytes32_text(x) => Some(Sol::Bytes32),
        Node::Str(x) if super::expr::is_address_text(x) => Some(Sol::Address),
        Node::Str(_) => Some(Sol::Str),
        Node::Binary { op, .. } if ["+", "-", "*", "/", "%"].contains(&op.as_str()) => {
            Some(Sol::Uint)
        }
        Node::Binary { .. } | Node::Unary { .. } => Some(Sol::Bool),
        _ => None,
    }
}

fn all_known(n: &Node, known: &BTreeSet<String>, s: &Schema) -> bool {
    idents(n)
        .iter()
        .all(|i| i == "caller" || known.contains(i) || is_place(s, i) || s.role_by_name(i).is_some())
}

/// Splits `a || b || c` into its branches.
fn disjuncts(n: &Node) -> Vec<&Node> {
    match n {
        Node::Binary { op, left, right } if op == "||" => {
            let mut v = disjuncts(left);
            v.extend(disjuncts(right));
            v
        }
        n => vec![n],
    }
}

fn eq_pin<'a>(c: &'a Node, x_ok: &dyn Fn(&str) -> bool) -> Option<(String, &'a Node)> {
    let Node::Binary { op, left, right } = c else { return None };
    if op != "==" {
        return None;
    }
    for (x, e) in [(left, right), (right, left)] {
        if let Node::Identifier(name) = x.as_ref() {
            if x_ok(name) && !idents(e).contains(name) {
                return Some((name.clone(), e.as_ref()));
            }
        }
    }
    None
}

/// The derivations the guard's pins give, in dependency order.
fn derive(
    s: &Schema,
    guard: Option<&Node>,
    candidates: &BTreeSet<String>,
    known0: &BTreeSet<String>,
    types: &BTreeMap<String, Sol>,
) -> Vec<Derived> {
    let Some(g) = guard else { return Vec::new() };
    // A name no conjunct could pin is a parameter: known from the start.
    let mut pinnable: BTreeSet<String> = BTreeSet::new();
    for c in g.conjuncts() {
        for branch in disjuncts(c) {
            for part in branch.conjuncts() {
                if let Node::Binary { op, left, right } = part {
                    if op == "==" {
                        for side in [left, right] {
                            match side.as_ref() {
                                Node::Identifier(x) => {
                                    pinnable.insert(x.clone());
                                }
                                Node::Field { object, .. } => {
                                    if let Node::Identifier(x) = object.as_ref() {
                                        pinnable.insert(x.clone());
                                    }
                                }
                                // Only a member list (a map of maps) is read
                                // backwards.
                                Node::Index { object, index } if matches!(object.as_ref(), Node::Index { .. }) => {
                                    if let Node::Identifier(x) = index.as_ref() {
                                        pinnable.insert(x.clone());
                                    }
                                }
                                _ => {}
                            }
                        }
                    }
                }
                let field = match part {
                    Node::Unary { operand, .. } => operand.as_ref(),
                    other => other,
                };
                if let Node::Field { object, .. } = field {
                    if let Node::Identifier(x) = object.as_ref() {
                        pinnable.insert(x.clone());
                    }
                }
            }
        }
    }
    let mut known = known0.clone();
    known.extend(candidates.iter().filter(|c| !pinnable.contains(*c)).cloned());
    let mut out: Vec<Derived> = Vec::new();
    let conj = g.conjuncts();
    let mk = |name: &str, pin: Pin, ty: Sol| Derived {
        name: name.to_string(),
        ident: ident(name),
        ty,
        pin,
    };
    for _ in 0..4 {
        let mut progress = false;
        for c in &conj {
            let snap = known.clone();
            let open = |n: &str| candidates.contains(n) && !snap.contains(n);
            // x == e
            if let Some((x, e)) = eq_pin(c, &|n| open(n)) {
                if all_known(e, &known, s) {
                    let ty = types.get(&x).cloned().unwrap_or(Sol::Uint);
                    out.push(mk(&x, Pin::Eq(e.clone()), ty));
                    known.insert(x);
                    progress = true;
                    continue;
                }
            }
            // M[k..][x] == e, M a member list.
            let mut reversed = false;
            if let Node::Binary { op, left, right } = c {
                if op == "==" {
                    for (lhs, e) in [(left, right), (right, left)] {
                        if let Node::Index { object, index } = lhs.as_ref() {
                            if let Node::Identifier(x) = index.as_ref() {
                                if !open(x) || !all_known(e, &known, s) {
                                    continue;
                                }
                                let mut keys = Vec::new();
                                let mut obj = object.as_ref();
                                while let Node::Index { object: o, index: i } = obj {
                                    keys.push(i.as_ref().clone());
                                    obj = o.as_ref();
                                }
                                keys.reverse();
                                let Node::Identifier(place) = obj else { continue };
                                let Some(st) = s.state_by_id(place) else { continue };
                                let t = ValueType::parse(&st.typ);
                                let member_list = t.depth() == keys.len() + 1
                                    && t.depth() == 2
                                    && t.leaf() == "address"
                                    && last_key(&t).map(|k| k.starts_with("uint")).unwrap_or(false);
                                if member_list && keys.iter().all(|k| all_known(k, &known, s)) {
                                    out.push(mk(
                                        x,
                                        Pin::Reverse {
                                            place: place.clone(),
                                            keys,
                                            value: e.as_ref().clone(),
                                        },
                                        Sol::Uint,
                                    ));
                                    known.insert(x.clone());
                                    progress = true;
                                    reversed = true;
                                    break;
                                }
                            }
                        }
                    }
                }
            }
            if reversed {
                continue;
            }
            // A disjunction whose every branch pins one name.
            let branches = disjuncts(c);
            if branches.len() >= 2 {
                let mut target: Option<String> = None;
                let mut arms = Vec::new();
                let mut ok = true;
                for b in &branches {
                    let parts = b.conjuncts();
                    let pin = parts.iter().enumerate().find_map(|(i, p)| {
                        eq_pin(p, &|n| open(n) && target.as_deref().map_or(true, |t| t == n))
                            .map(|(x, e)| (i, x, e))
                    });
                    let Some((i, x, e)) = pin else {
                        ok = false;
                        break;
                    };
                    let conds: Vec<Node> = parts
                        .iter()
                        .enumerate()
                        .filter(|(j, _)| *j != i)
                        .map(|(_, p)| (*p).clone())
                        .collect();
                    if !conds.iter().all(|p| all_known(p, &known, s)) || !all_known(e, &known, s) {
                        ok = false;
                        break;
                    }
                    target = Some(x);
                    arms.push((conds, e.clone()));
                }
                if ok {
                    if let Some(x) = target {
                        let ty = types.get(&x).cloned().unwrap_or(Sol::Uint);
                        out.push(mk(&x, Pin::Branches(arms), ty));
                        known.insert(x);
                        progress = true;
                        continue;
                    }
                }
            }
        }
        // Struct fields.
        let mut fields: BTreeMap<String, Vec<(String, Result<Node, bool>)>> = BTreeMap::new();
        for c in &conj {
            let (field_node, pin): (&Node, Result<Node, bool>) = match c {
                Node::Binary { op, left, right } if op == "==" => {
                    match (left.as_ref(), right.as_ref()) {
                        (f @ Node::Field { .. }, e) | (e, f @ Node::Field { .. })
                            if !matches!(e, Node::Field { .. }) || true =>
                        {
                            (f, Ok(e.clone()))
                        }
                        _ => continue,
                    }
                }
                Node::Unary { op, operand } if op == "!" => (operand.as_ref(), Err(false)),
                f @ Node::Field { .. } => (f, Err(true)),
                _ => continue,
            };
            let Node::Field { object, field } = field_node else { continue };
            let Node::Identifier(x) = object.as_ref() else { continue };
            if !candidates.contains(x) || known.contains(x) {
                continue;
            }
            if let Ok(e) = &pin {
                if !all_known(e, &known, s) {
                    continue;
                }
            }
            fields.entry(x.clone()).or_default().push((field.clone(), pin));
        }
        for (x, fs) in fields {
            let Some(Sol::Struct(sname)) = types.get(&x) else { continue };
            let Some(st) = s.struct_type(sname) else { continue };
            let pinned: BTreeSet<&str> = fs.iter().map(|(f, _)| f.as_str()).collect();
            if st.fields.iter().all(|f| pinned.contains(f.name.as_str())) {
                let mut ordered = Vec::new();
                for f in &st.fields {
                    let p = fs.iter().find(|(n, _)| n == &f.name).unwrap();
                    ordered.push(p.clone());
                }
                out.push(mk(&x, Pin::Fields(ordered), Sol::Struct(sname.clone())));
                known.insert(x);
                progress = true;
            }
        }
        if !progress {
            break;
        }
    }
    out
}

fn last_key(t: &ValueType) -> Option<&str> {
    match t {
        ValueType::Map { key, elem } => match elem.as_ref() {
            ValueType::Map { .. } => last_key(elem),
            _ => Some(key),
        },
        _ => None,
    }
}

/// The errors a standard's element refs name for a clause: OZ anchors
/// whose member is a declared error.
fn cited_error(s: &Schema, refs: &BTreeMap<String, Vec<String>>, key: &str) -> Option<String> {
    let iris = refs.get(key)?;
    for iri in iris {
        let frag = iri.rsplit_once('#')?.1;
        let member = frag.split('-').nth(1)?;
        if s.errors.iter().any(|e| e.id == member) {
            return Some(member.to_string());
        }
    }
    None
}

fn view_of(s: &Schema, a: &Action, name: &str, call: &str) -> Result<View, String> {
    let ins: Vec<&pflow_tokenmodel::Arc> = s.arcs.iter().filter(|x| x.target == a.id).collect();
    let scalar_in = |v: &str| {
        ins.iter()
            .find(|x| x.keys.is_empty() && x.value == v)
            .map(|x| x.source.clone())
    };
    let owner = call
        .split_once('(')
        .and_then(|(_, r)| r.split_once(')'))
        .map(|(o, _)| o.trim().to_string())
        .unwrap_or_default();
    let bal = ins
        .iter()
        .find(|x| x.keys == [owner.clone()] && x.value == "shares")
        .map(|x| x.source.clone());
    match name {
        "maxWithdraw" => Ok(View::MaxWithdraw {
            balances: bal.ok_or("maxWithdraw: no share balance arc keyed by its owner")?,
            supply: scalar_in("shares").ok_or("maxWithdraw: no share supply arc")?,
            assets: scalar_in("assets").ok_or("maxWithdraw: no total assets arc")?,
            owner,
        }),
        "maxRedeem" => Ok(View::MaxRedeem {
            balances: bal.ok_or("maxRedeem: no share balance arc keyed by its owner")?,
            owner,
        }),
        "vestedAmount" => {
            let g = guard::compile(&a.guard).ok().flatten();
            let mut sch = None;
            if let Some(g) = &g {
                for i in idents(g) {
                    if let Some(st) = s.state_by_id(&i) {
                        let t = ValueType::parse(&st.typ);
                        if t.depth() == 1 && s.struct_type(t.leaf()).is_some() {
                            sch = Some(i.clone());
                        }
                    }
                }
            }
            Ok(View::Vested {
                schedules: sch.ok_or("vestedAmount: the guard reads no schedule map")?,
                token: "tokenId".into(),
            })
        }
        _ => Err(format!("view binding {name} ({call}): no computation known")),
    }
}

fn callback_of(call: &str) -> Result<Callback, String> {
    // `to.code.length == 0 || IERC721Receiver(to).onERC721Received(a, b) == ...`
    let (target, rest) = call
        .split_once(".code.length")
        .ok_or_else(|| format!("callback {call:?}: no code check"))?;
    let rest = rest.trim_start();
    let eoa_accepts = rest.starts_with("== 0");
    let (iface, rest) = rest
        .split_once("IERC")
        .map(|(_, r)| r)
        .and_then(|r| r.split_once('('))
        .ok_or_else(|| format!("callback {call:?}: no interface"))?;
    let (_, rest) = rest.split_once(").").ok_or("callback: no method")?;
    let (method, rest) = rest.split_once('(').ok_or("callback: no arguments")?;
    let mut depth = 0usize;
    let mut end = None;
    for (i, ch) in rest.char_indices() {
        match ch {
            '(' => depth += 1,
            ')' if depth == 0 => {
                end = Some(i);
                break;
            }
            ')' => depth -= 1,
            _ => {}
        }
    }
    let args = &rest[..end.ok_or("callback: unclosed arguments")?];
    Ok(Callback {
        target: target.trim().to_string(),
        eoa_accepts,
        interface: format!("IERC{iface}"),
        method: method.to_string(),
        args: args.split(',').map(|x| x.trim().to_string()).collect(),
    })
}

/// Plans every transition of `schema`, whose element refs are `refs` (keyed
/// `<net>#<kind>:<local>`).
pub fn plan(
    schema: &Schema,
    net: &str,
    refs: &BTreeMap<String, Vec<String>>,
) -> Result<Vec<Plan>, String> {
    schema
        .actions
        .iter()
        .map(|a| plan_one(schema, net, refs, a))
        .collect()
}

fn plan_one(
    s: &Schema,
    net: &str,
    refs: &BTreeMap<String, Vec<String>>,
    a: &Action,
) -> Result<Plan, String> {
    let mut untranslatable = None;
    let access = match acl::parse_access(&a.access) {
        Ok(x) => x,
        Err(e) => {
            untranslatable = Some(e.to_string());
            Access::Anyone
        }
    };
    let access_node = match acl::access_guard(s, a) {
        Ok(n) => n,
        Err(e) => {
            untranslatable.get_or_insert(e.to_string());
            None
        }
    };
    let guard = match acl::action_guard(s, a) {
        Ok(n) => n,
        Err(e) => {
            untranslatable.get_or_insert(e.to_string());
            None
        }
    };
    for n in [&access_node, &guard].into_iter().flatten() {
        if let Err(e) = eval::portable(n) {
            untranslatable.get_or_insert(e);
        }
    }
    let raw_access = match &access {
        Access::OnlyRole(r) => Some(r.clone()),
        _ => None,
    };
    let names = free_names(s, a, guard.as_ref(), raw_access.as_ref());

    // The cited signature.
    let trefs = refs
        .get(&format!("{net}#transition:{}", a.id))
        .cloned()
        .unwrap_or_default();
    let cited = trefs
        .iter()
        .find_map(|iri| ABI.iter().find(|(k, _, _)| iri.ends_with(k)).map(|e| (iri.clone(), *e)));
    let mut known_types: BTreeMap<String, Sol> = BTreeMap::new();
    let mut abi_names: Vec<String> = Vec::new();
    let mut returns_bool = false;
    if let Some((iri, (_, ns, rb))) = &cited {
        returns_bool = *rb;
        let types = iri_types(iri).filter(|t| t.len() == ns.len());
        for (i, n) in ns.iter().enumerate() {
            abi_names.push(n.to_string());
            if let Some(ts) = &types {
                known_types.insert(n.to_string(), sol_of_abi_type(&ts[i]));
            }
        }
    }
    for b in &a.bindings {
        known_types.insert(b.name.clone(), Sol::of_scalar(s, &b.typ).unwrap_or(Sol::Uint));
    }
    let mut all_names = names.clone();
    for n in &abi_names {
        if !all_names.contains(n) {
            all_names.push(n.clone());
        }
    }
    let types = infer_types(s, a, &all_names, guard.as_ref(), &known_types);

    let candidates: BTreeSet<String> = names
        .iter()
        .filter(|n| !abi_names.contains(n))
        .cloned()
        .collect();
    let mut known: BTreeSet<String> = abi_names.iter().cloned().collect();
    known.extend(a.bindings.iter().map(|b| b.name.clone()));
    known.extend(names.iter().filter(|n| !candidates.contains(*n)).cloned());
    let derived = derive(s, guard.as_ref(), &candidates, &known, &types);
    let derived_names: BTreeSet<&str> = derived.iter().map(|d| d.name.as_str()).collect();

    let mut params: Vec<Param> = Vec::new();
    let push_param = |n: &str, params: &mut Vec<Param>| {
        if !params.iter().any(|p| p.name == n) {
            params.push(Param {
                name: n.to_string(),
                ident: ident(n),
                ty: types.get(n).cloned().unwrap_or(Sol::Uint),
            });
        }
    };
    for n in &abi_names {
        push_param(n, &mut params);
    }
    for n in &names {
        if !derived_names.contains(n.as_str()) {
            push_param(n, &mut params);
        }
    }

    // Declared bindings.
    let mut declared = Vec::new();
    for b in &a.bindings {
        let how = match b.source {
            BindingSource::Clock => How::Clock,
            BindingSource::View => How::View(view_of(s, a, &b.name, &b.call)?),
            BindingSource::Signature => {
                if !b.call.contains("Permit(owner, spender, value, nonces[owner], deadline)") {
                    return Err(format!("signature binding {}: only EIP-2612 Permit is known", b.name));
                }
                for (n, t) in [("v", Sol::U8), ("r", Sol::Bytes32), ("s", Sol::Bytes32)] {
                    if !params.iter().any(|p| p.name == n) {
                        params.push(Param { name: n.into(), ident: n.into(), ty: t });
                    }
                }
                How::Permit { nonces: "nonces".into() }
            }
            BindingSource::Callback => {
                let cb = callback_of(&b.call)?;
                if cb.args.iter().any(|x| x == "data") && !params.iter().any(|p| p.name == "data") {
                    params.push(Param { name: "data".into(), ident: "data".into(), ty: Sol::Bytes });
                }
                How::Callback(cb)
            }
            BindingSource::Verifier => {
                let inputs: Vec<String> = params
                    .iter()
                    .filter(|p| p.ty.is_numeric())
                    .map(|p| p.name.clone())
                    .collect();
                if !params.iter().any(|p| p.name == "proof") {
                    params.push(Param { name: "proof".into(), ident: "proof".into(), ty: Sol::Bytes });
                }
                How::Verifier { inputs }
            }
        };
        declared.push(Declared {
            name: b.name.clone(),
            ident: if b.source == BindingSource::Clock { ident(&b.name) } else { format!("{}_", b.name) },
            ty: Sol::of_scalar(s, &b.typ).unwrap_or(Sol::Uint),
            source: b.source,
            how,
        });
    }

    // Variables.
    let mut vars: BTreeMap<String, Var> = BTreeMap::new();
    for p in &params {
        vars.insert(p.name.clone(), Var { expr: p.ident.clone(), ty: p.ty.clone() });
    }
    for d in &declared {
        let expr = match &d.how {
            How::Clock => "block.timestamp".to_string(),
            _ => d.ident.clone(),
        };
        vars.insert(d.name.clone(), Var { expr, ty: d.ty.clone() });
    }
    for d in &derived {
        let ty = if d.ty.is_numeric() { Sol::Int } else { d.ty.clone() };
        vars.insert(d.name.clone(), Var { expr: d.ident.clone(), ty });
    }

    let cx = Cx { schema: s, vars: &vars };
    let mut unsupported = None;
    // Every derivation and clause must compile.
    for d in &derived {
        if let Err(e) = check_pin(&cx, &d.pin) {
            unsupported.get_or_insert(format!("pin of {}: {e}", d.name));
        }
    }

    // Access.
    let access_check = match &access {
        Access::Anyone => AccessCheck::None,
        Access::OnlyOwner => AccessCheck::OnlyOwner,
        Access::OnlyRole(r) => match role_expr(&cx, s, r) {
            Ok(x) => AccessCheck::OnlyRole(x),
            Err(e) => {
                unsupported.get_or_insert(format!("access: {e}"));
                AccessCheck::None
            }
        },
    };

    // Clauses.
    let callbacks: BTreeSet<&str> = a
        .bindings
        .iter()
        .filter(|b| b.source == BindingSource::Callback)
        .map(|b| b.name.as_str())
        .collect();
    let mut clauses = Vec::new();
    if let Some(g) = &guard {
        for (i, c) in g.conjuncts().into_iter().enumerate() {
            let index = i + 1;
            let deferred = match c {
                Node::Identifier(n) if callbacks.contains(n.as_str()) => Some(n.clone()),
                _ => None,
            };
            if deferred.is_none() {
                if let Err(e) = cx.compile(c).and_then(|e| cx.tri_of(e)) {
                    unsupported.get_or_insert(format!("clause {index}: {e}"));
                }
                for cb in &callbacks {
                    if idents(c).iter().any(|x| x == cb) {
                        unsupported.get_or_insert(format!(
                            "clause {index} reads the callback binding {cb} inside an expression"
                        ));
                    }
                }
            }
            let key = format!("{net}#clause:{}/{index}", a.id);
            let error = clause_error(&cx, s, c, cited_error(s, refs, &key), deferred.as_deref(), &declared, index);
            clauses.push(Clause {
                index,
                node: c.clone(),
                deferred,
                error,
            });
        }
    }
    if let Some(n) = &access_node {
        if let Err(e) = cx.compile(n).and_then(|e| cx.tri_of(e)) {
            unsupported.get_or_insert(format!("access: {e}"));
        }
    }

    Ok(Plan {
        transition: a.id.clone(),
        function: ident(&a.id),
        cited: cited.map(|(iri, _)| iri),
        params,
        derived,
        declared,
        access: access_check,
        access_node,
        clauses,
        untranslatable,
        unsupported,
        returns_bool,
        vars,
    })
}

fn check_pin(cx: &Cx, p: &Pin) -> Result<(), String> {
    match p {
        Pin::Eq(e) => cx.compile(e).map(|_| ()),
        Pin::Fields(fs) => {
            for (_, f) in fs {
                if let Ok(e) = f {
                    cx.compile(e)?;
                }
            }
            Ok(())
        }
        Pin::Reverse { keys, value, .. } => {
            for k in keys {
                cx.compile(k)?;
            }
            cx.compile(value).map(|_| ())
        }
        Pin::Branches(bs) => {
            for (conds, e) in bs {
                for c in conds {
                    cx.compile(c).and_then(|x| cx.tri_of(x))?;
                }
                cx.compile(e)?;
            }
            Ok(())
        }
    }
}

/// An `onlyRole` argument as a bytes32 expression: a declared role's
/// constant, `getRoleAdmin(role)`, or any bytes32 expression.
fn role_expr(cx: &Cx, s: &Schema, r: &Node) -> Result<String, String> {
    match r {
        Node::Identifier(n) if s.role_by_name(n).is_some() && !is_place(s, n) => Ok(n.clone()),
        Node::Call { func, args } if func == "getRoleAdmin" && args.len() == 1 => {
            Ok(format!("getRoleAdmin({})", role_expr(cx, s, &args[0])?))
        }
        other => {
            let d = acl::desugar(other, s).map_err(|e| e.to_string())?;
            cx.convert(cx.compile(&d)?, &Sol::Bytes32, false)
        }
    }
}

fn clause_error(
    cx: &Cx,
    s: &Schema,
    clause: &Node,
    cited: Option<String>,
    deferred: Option<&str>,
    declared: &[Declared],
    index: usize,
) -> ClauseError {
    let pick = |want: &dyn Fn(&str) -> bool| s.errors.iter().find(|e| want(&e.id)).map(|e| e.id.clone());
    let name = cited.or_else(|| {
        let d = deferred?;
        let cb = declared.iter().find(|x| x.name == d)?;
        let How::Callback(c) = &cb.how else { return None };
        if c.interface.starts_with("IERC1363") {
            if c.method == "onApprovalReceived" {
                pick(&|e| e.ends_with("ApproveFailed"))
            } else {
                pick(&|e| e.ends_with("TransferFailed"))
            }
        } else {
            pick(&|e| e.ends_with("InvalidReceiver"))
        }
    });
    let Some(name) = name else {
        return ClauseError {
            name: "PflowGuardFalse".into(),
            args: vec![index.to_string()],
        };
    };
    let decl = s.errors.iter().find(|e| e.id == name).unwrap();
    // `x != address(0)` names the address argument.
    let nonzero = match clause {
        Node::Binary { op, left, right } if op == "!=" => match right.as_ref() {
            Node::Call { func, .. } if func == "address" => Some(left.as_ref().clone()),
            _ => None,
        },
        _ => None,
    };
    let cmp = match clause {
        Node::Binary { op, left, right } if [">=", ">", "<=", "<"].contains(&op.as_str()) => {
            Some((op.as_str(), left.as_ref().clone(), right.as_ref().clone()))
        }
        _ => None,
    };
    let addr_params = decl.parameters.iter().filter(|p| p.typ == "address").count();
    let mut args = Vec::new();
    for p in &decl.parameters {
        let t = sol_of_abi_type(&p.typ);
        let mut cands: Vec<Node> = Vec::new();
        if p.typ == "address" && addr_params == 1 {
            if let Some(n) = &nonzero {
                cands.push(n.clone());
            }
        }
        let id = |x: &str| Node::Identifier(x.to_string());
        match p.name.as_str() {
            "balance" | "allowance" => {
                if let Some((op, l, r)) = &cmp {
                    cands.push(if op.starts_with('>') { l.clone() } else { r.clone() });
                }
            }
            "needed" | "max" => {
                if let Some((op, l, r)) = &cmp {
                    cands.push(if op.starts_with('>') { r.clone() } else { l.clone() });
                    if p.name == "max" {
                        cands.reverse();
                    }
                }
            }
            _ => {}
        }
        cands.push(id(&p.name));
        let syn: &[&str] = match p.name.as_str() {
            "receiver" => &["to", "receiver"],
            "sender" => &["from", "account", "caller"],
            "spender" => &["spender", "caller"],
            "owner" => &["from", "owner", "shareOwner", "account", "caller"],
            "operator" => &["operator", "caller"],
            "approver" | "account" => &["caller"],
            "tokenId" => &["tokenId", "id"],
            _ => &[],
        };
        cands.extend(syn.iter().map(|x| id(x)));
        if p.name == "idsLength" || p.name == "valuesLength" {
            let arr = if p.name == "idsLength" { "ids" } else { "values" };
            cands.insert(
                0,
                Node::Call {
                    func: "len".into(),
                    args: vec![id(arr)],
                },
            );
        }
        let got = cands.iter().find_map(|n| {
            let e = cx.compile(n).ok()?;
            match (&t, e) {
                (Sol::Uint, e @ (E::I(_) | E::V(..))) => cx.int_of(e).ok().map(|i| format!("uint256({i})")),
                (t, e) => cx.convert(e, t, true).ok(),
            }
        });
        args.push(got.unwrap_or_else(|| match t {
            Sol::Address => "address(0)".into(),
            Sol::Bool => "false".into(),
            Sol::Bytes32 => "bytes32(0)".into(),
            _ => "0".into(),
        }));
    }
    ClauseError { name, args }
}

/// The storage variable of a place, re-exported for the source writer.
pub fn place_var(p: &str) -> String {
    storage(p)
}
