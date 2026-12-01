//! The builder the standards are written with, and the IRIs they cite.

use std::collections::BTreeMap;

use serde_json::Value;

use super::{Include, Link, Standard};
use crate::schema::{
    Action, Arc, Binding, BindingSource, ClauseError, Constraint, Emit, ErrorDecl, Event,
    EventParameter, Field, Interface, Kind, Param, Role, Schema, State, StructType, View,
};

/// The IRI of an EIP, or of one of its terms (`eip(20, "transfer")`).
pub fn eip(n: u32, term: &str) -> String {
    if term.is_empty() {
        format!("https://eips.ethereum.org/EIPS/eip-{n}")
    } else {
        format!("https://eips.ethereum.org/EIPS/eip-{n}#{term}")
    }
}

/// The IRI of an OpenZeppelin Contracts 5.x API entry: `page` is the API
/// page (`access`, `token/ERC20`), `contract` the contract, `member` a
/// function, modifier, event, error or storage name (empty for the
/// contract itself).
pub fn oz(page: &str, contract: &str, member: &str) -> String {
    if member.is_empty() {
        format!("https://docs.openzeppelin.com/contracts/5.x/api/{page}#{contract}")
    } else {
        format!("https://docs.openzeppelin.com/contracts/5.x/api/{page}#{contract}-{member}")
    }
}

/// The OpenZeppelin API page and contract an error of `draft-IERC6093`
/// (or of an access contract) is documented under.
fn oz_error_page(e: &str) -> Option<(&'static str, &'static str)> {
    Some(if e.starts_with("ERC20") {
        ("token/ERC20", "ERC20")
    } else if e.starts_with("ERC721") {
        ("token/ERC721", "ERC721")
    } else if e.starts_with("ERC1155") {
        ("token/ERC1155", "ERC1155")
    } else if e.starts_with("ERC4626") {
        ("token/ERC20", "ERC4626")
    } else if e.starts_with("ERC2612") {
        ("token/ERC20", "ERC20Permit")
    } else if e.starts_with("Ownable") {
        ("access", "Ownable")
    } else if e.starts_with("AccessControl") {
        ("access", "AccessControl")
    } else {
        return None;
    })
}

/// A naming prefix: the empty prefix for a standalone standard, `vault` for
/// the vault inside the Combined schema (`vaultBalances`, `vaultDeposit`,
/// `VaultDeposit`).
#[derive(Debug, Clone, Copy)]
pub struct P(pub &'static str);

fn cap(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

impl P {
    /// A place or action name.
    pub fn n(&self, base: &str) -> String {
        if self.0.is_empty() {
            base.to_string()
        } else {
            format!("{}{}", self.0, cap(base))
        }
    }

    /// An event or error name.
    pub fn ev(&self, base: &str) -> String {
        if self.0.is_empty() {
            base.to_string()
        } else {
            format!("{}{}", cap(self.0), base)
        }
    }
}

/// A standard under construction.
pub struct B {
    pub id: String,
    pub s: Schema,
    pub refs: BTreeMap<String, Vec<String>>,
    pub includes: Vec<Include>,
}

impl B {
    pub fn new(name: &str) -> Self {
        let mut s = Schema::new(name);
        s.version = "1.0.0".into();
        B {
            id: format!("pflow/{name}"),
            s,
            refs: BTreeMap::new(),
            includes: Vec::new(),
        }
    }

    /// Cites `iri` for the element `kind:local`.
    pub fn r(&mut self, kind: &str, local: &str, iri: String) -> &mut Self {
        let v = self
            .refs
            .entry(format!("{}#{kind}:{local}", self.id))
            .or_default();
        if !v.contains(&iri) {
            v.push(iri);
        }
        self
    }

    pub fn place(&mut self, id: &str, typ: &str, exported: bool, initial: Option<Value>) {
        self.s.add_state(State {
            id: id.into(),
            kind: Kind::Data,
            typ: typ.into(),
            exported,
            initial,
            ..Default::default()
        });
    }

    pub fn token(&mut self, id: &str, initial: i64) {
        self.s.add_token_state(id, initial);
    }

    pub fn action(&mut self, id: &str, access: &str, guard: &str, event: &str) {
        self.s.add_action(Action {
            id: id.into(),
            access: access.into(),
            guard: guard.into(),
            event_id: event.into(),
            ..Default::default()
        });
    }

    fn act_mut(&mut self, id: &str) -> &mut Action {
        self.s
            .actions
            .iter_mut()
            .find(|a| a.id == id)
            .unwrap_or_else(|| panic!("no action {id}"))
    }

    /// Appends `extra` to an action's guard with `&&`.
    pub fn and_guard(&mut self, action: &str, extra: &str) {
        let a = self.act_mut(action);
        a.guard = if a.guard.is_empty() {
            extra.to_string()
        } else {
            format!("{} && {extra}", a.guard)
        };
    }

    /// The number of top-level conjuncts in an action's guard.
    pub fn clause_count(&self, action: &str) -> usize {
        let a = self.s.action_by_id(action).expect("action");
        crate::guard::compile(&a.guard)
            .ok()
            .flatten()
            .map(|g| g.conjuncts().len())
            .unwrap_or(0)
    }

    /// Event parameter name to the expression it carries, for an action.
    pub fn eb(&mut self, action: &str, pairs: &[(&str, &str)]) {
        let a = self.act_mut(action);
        let m = a.event_bindings.get_or_insert_with(Default::default);
        for (k, v) in pairs {
            m.insert(k.to_string(), v.to_string());
        }
    }

    /// Clause `clause` of `action` reverts with OZ's `error(args...)`.
    /// The error must be declared ([`B::error`]) by the time the standard
    /// is finished.
    pub fn err(&mut self, action: &str, clause: usize, error: &str, args: &[&str]) {
        let a = self.act_mut(action);
        a.errors.retain(|e| e.clause != clause);
        a.errors.push(ClauseError {
            clause,
            error: error.into(),
            args: args.iter().map(|x| x.to_string()).collect(),
        });
        a.errors.sort_by_key(|e| e.clause);
    }

    /// `action` also emits `event` (parameter, expression pairs) when
    /// `when` holds.
    pub fn emit(&mut self, action: &str, event: &str, when: &str, pairs: &[(&str, &str)]) {
        let e = Emit {
            event: event.into(),
            bindings: pairs
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
            when: when.into(),
        };
        self.act_mut(action).emits.push(e);
    }

    /// The deployment emits `event`.
    pub fn genesis_event(&mut self, event: &str, pairs: &[(&str, &str)]) {
        self.s.genesis_events.push(Emit {
            event: event.into(),
            bindings: pairs
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
            when: String::new(),
        });
    }

    /// A declared view; replaces one of the same name.
    pub fn view(&mut self, v: View) {
        self.s.views.retain(|x| x.name != v.name);
        self.s.views.push(v);
    }

    /// A constant view backed by the genesis parameter `param` of type `ty`.
    pub fn const_view(&mut self, name: &str, ty: &str, param: &str) {
        self.genesis(param, ty);
        self.view(View {
            name: name.into(),
            returns: ty.into(),
            value: format!("${param}"),
            ..Default::default()
        });
    }

    /// An ERC-165 interface `supportsInterface` reports (IERC165 is added
    /// with the first).
    pub fn interface(&mut self, name: &str, id: &str) {
        if self.s.interfaces.is_empty() {
            self.s.interfaces.push(Interface {
                name: "IERC165".into(),
                id: "0x01ffc9a7".into(),
            });
        }
        if !self.s.interfaces.iter().any(|i| i.name == name) {
            self.s.interfaces.push(Interface {
                name: name.into(),
                id: id.into(),
            });
        }
    }

    pub fn bind(&mut self, action: &str, name: &str, typ: &str, source: BindingSource, call: &str) {
        self.act_mut(action).bindings.push(Binding {
            name: name.into(),
            typ: typ.into(),
            source,
            call: call.into(),
            // The hook's receiver is the account the call text tests for
            // code (`to.code.length ...`).
            receiver: match source {
                BindingSource::Callback => call
                    .split_once(".code.length")
                    .map(|(r, _)| r.trim().to_string())
                    .expect("a callback binding's call tests its receiver's code"),
                _ => String::new(),
            },
        });
    }

    fn push_arc(&mut self, src: &str, tgt: &str, keys: &[&str], value: &str, batch: bool) {
        self.s.add_arc(Arc {
            source: src.into(),
            target: tgt.into(),
            keys: keys.iter().map(|k| k.to_string()).collect(),
            value: value.into(),
            batch,
            ..Default::default()
        });
    }

    pub fn arc(&mut self, src: &str, tgt: &str, keys: &[&str], value: &str) {
        self.push_arc(src, tgt, keys, value, false);
    }

    pub fn batch_arc(&mut self, src: &str, tgt: &str, keys: &[&str], value: &str) {
        self.push_arc(src, tgt, keys, value, true);
    }

    pub fn event(&mut self, id: &str, params: &[(&str, &str, bool)]) {
        let sig = format!(
            "{}({})",
            id,
            params.iter().map(|p| p.1).collect::<Vec<_>>().join(",")
        );
        if self.s.event_by_id(id).is_some() {
            return;
        }
        self.s.add_event(Event {
            id: id.into(),
            signature: sig,
            topic: String::new(),
            parameters: params
                .iter()
                .map(|(n, t, i)| EventParameter {
                    name: n.to_string(),
                    typ: t.to_string(),
                    indexed: *i,
                })
                .collect(),
        });
    }

    pub fn error(&mut self, id: &str, params: &[(&str, &str)]) {
        if self.s.errors.iter().any(|e| e.id == id) {
            return;
        }
        self.s.errors.push(ErrorDecl {
            id: id.into(),
            signature: format!(
                "{}({})",
                id,
                params.iter().map(|p| p.1).collect::<Vec<_>>().join(",")
            ),
            parameters: params
                .iter()
                .map(|(n, t)| EventParameter {
                    name: n.to_string(),
                    typ: t.to_string(),
                    indexed: false,
                })
                .collect(),
        });
    }

    pub fn constraint(&mut self, id: &str, expr: &str) {
        self.s.add_constraint(Constraint {
            id: id.into(),
            expr: expr.into(),
        });
    }

    pub fn role(&mut self, name: &str, id: &str, admin: &str) {
        if self.s.role_by_name(name).is_none() {
            self.s.roles.push(Role {
                name: name.into(),
                id: id.into(),
                admin: admin.into(),
            });
        }
    }

    pub fn genesis(&mut self, name: &str, typ: &str) {
        if !self.s.genesis.iter().any(|p| p.name == name) {
            self.s.genesis.push(Param {
                name: name.into(),
                typ: typ.into(),
            });
        }
    }

    pub fn struct_type(&mut self, name: &str, fields: &[(&str, &str)]) {
        if self.s.struct_type(name).is_none() {
            self.s.types.push(StructType {
                name: name.into(),
                fields: fields
                    .iter()
                    .map(|(n, t)| Field {
                        name: n.to_string(),
                        typ: t.to_string(),
                    })
                    .collect(),
            });
        }
    }

    /// Records that this standard includes `standard`, with a guard link
    /// for every action whose access modifier reads `place` there.
    pub fn include(&mut self, standard: &str, place: &str, modifier: &str) {
        let mut links = Vec::new();
        for a in &self.s.actions {
            if let Ok(acc) = crate::acl::parse_access(&a.access) {
                if acc.modifier() == Some(modifier) {
                    let cond = crate::acl::access_guard(&self.s, a)
                        .ok()
                        .flatten()
                        .map(|n| n.to_string())
                        .unwrap_or_default();
                    links.push(Link {
                        kind: "guard".into(),
                        from: format!("{}#transition:{}", self.id, a.id),
                        to: format!("{standard}#place:{place}"),
                        condition: cond,
                    });
                }
            }
        }
        self.includes.push(Include {
            standard: standard.into(),
            links,
        });
    }

    /// Records a part of a composite (no guard links).
    pub fn part(&mut self, standard: &str) {
        self.includes.push(Include {
            standard: standard.into(),
            links: Vec::new(),
        });
    }

    pub fn finish(mut self, title: &str, refs: Vec<String>, provenance: &[&str]) -> Standard {
        // Every clause error is declared and names a clause that exists.
        for a in &self.s.actions {
            let n = crate::guard::compile(&a.guard)
                .ok()
                .flatten()
                .map(|g| g.conjuncts().len())
                .unwrap_or(0);
            for e in &a.errors {
                assert!(
                    e.clause >= 1 && e.clause <= n,
                    "{}: {} clause {} of {n}",
                    self.id,
                    a.id,
                    e.clause
                );
                assert!(
                    self.s.errors.iter().any(|d| d.id == e.error),
                    "{}: {} names undeclared error {}",
                    self.id,
                    a.id,
                    e.error
                );
            }
        }
        // ... and cites the OpenZeppelin error it reverts with, where it is one.
        let cites: Vec<(String, String)> = self
            .s
            .actions
            .iter()
            .flat_map(|a| {
                a.errors
                    .iter()
                    .filter_map(|e| oz_error_page(&e.error).map(|(page, c)| {
                        let params = self
                            .s
                            .errors
                            .iter()
                            .find(|d| d.id == e.error)
                            .map(|d| d.parameters.iter().map(|p| p.typ.as_str()).collect::<Vec<_>>().join("-"))
                            .unwrap_or_default();
                        (
                            format!("{}/{}", a.id, e.clause),
                            oz(page, c, &format!("{}-{params}-", e.error)),
                        )
                    }))
                    .collect::<Vec<_>>()
            })
            .collect();
        for (local, iri) in cites {
            self.r("clause", &local, iri);
        }
        // Every access modifier cites the OpenZeppelin modifier it is.
        let mut acl_refs = Vec::new();
        for a in &self.s.actions {
            if let Ok(acc) = crate::acl::parse_access(&a.access) {
                match acc.modifier() {
                    Some("onlyOwner") => acl_refs.push((
                        format!("{}/onlyOwner", a.id),
                        oz("access", "Ownable", "onlyOwner--"),
                    )),
                    Some("onlyRole") => acl_refs.push((
                        format!("{}/onlyRole", a.id),
                        oz("access", "AccessControl", "onlyRole-bytes32-"),
                    )),
                    _ => {}
                }
            }
        }
        for (local, iri) in acl_refs {
            self.r("acl", &local, iri);
        }
        Standard {
            id: self.id,
            title: title.into(),
            refs,
            provenance: provenance.iter().map(|s| s.to_string()).collect(),
            includes: self.includes,
            schema: self.s,
            element_refs: self.refs,
        }
    }
}
