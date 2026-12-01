//! The canonical contract standards: one reference schema per standard,
//! the target every backend (pflow-solidity, pflow-solana,
//! pflow-cosmwasm, pflow-cel in Rust and Go) implements identically.
//!
//! [`all`] is the list, in a fixed order, each [`Standard`] with a stable
//! id (`pflow/ERC20`). Every backend's verify and every README parity
//! table is generated from it, and pflow-cel's conformance vectors cover
//! each one. `docs/standards.md` gives each schema's provenance, every
//! reconciliation and model fix with its EIP or OpenZeppelin citation, and
//! the binding contract per backend.
//!
//! - Access control follows OpenZeppelin Contracts 5.x (MIT): [`ownable`]
//!   and [`access_control`] are mixins composed into a standard, not
//!   copies. Their state is places of the net ([`crate::acl`]).
//! - The ERC schemas reconcile go-pflow's `examples/erc` and bitwrap-io's
//!   `erc/` (both kept, frozen, in [`crate::erc`]) into one reference each:
//!   bitwrap's explicit arc values and batch actions, go-pflow's
//!   constraints, EIP and OpenZeppelin semantics where the two disagree or
//!   are wrong.
//! - Integers stay within `int64` (CEL's integer): every value these
//!   schemas and their vectors use is at most 2^63-1.
//!
//! # Element ids
//!
//! Every element is addressable as `<net-id>#<kind>:<local>`, the scheme
//! the pflow ontology's contract graph reads (ontology-pflow-xyz
//! `docs/contract-manifest.md`): `place`, `transition`, `event`, `role`,
//! `constraint` by id; `guard:<t>`; `clause:<t>/<n>`, the 1-based top-level
//! `&&` conjunct of the guard as written; `acl:<t>/onlyOwner` or
//! `acl:<t>/onlyRole`, an access modifier (not counted among clauses);
//! `acl:<t>/<n>`, the ACL rule clause n states when it checks the caller
//! ([`crate::acl::clause_rules`]: `role`, `owner`, `operator`,
//! `allowance` or `caller`); `view` and `interface` by name (format 1.1);
//! `arc:<source>-><target>`, with `~k` for the k-th arc (k >= 2) between
//! the same pair. [`element_ids`] lists them; [`Standard::element_refs`]
//! keys EIP and OpenZeppelin IRIs by them.

mod acl_mixins;
mod build;
mod composite;
mod defi;
pub mod bounded;
pub mod enumerate;
pub mod reference;
mod tokens;
pub mod walk;

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;

use crate::guard;
use crate::schema::Schema;

pub use acl_mixins::{access_control, ownable, MINTER_ROLE, MINTER_ROLE_ID};

/// A composition a standard makes: the standard it includes (a mixin, or a
/// part of a composite) and the guard links from its gated transitions to
/// the places they observe.
#[derive(Debug, Clone, Serialize)]
pub struct Include {
    pub standard: String,
    pub links: Vec<Link>,
}

/// A link in go-pflow `metamodel.Link`'s vocabulary. A guard link runs
/// from the gated transition to the observed place; `condition` is the
/// guard conjunct it lowers to.
#[derive(Debug, Clone, Serialize)]
pub struct Link {
    pub kind: String,
    pub from: String,
    pub to: String,
    pub condition: String,
}

/// One canonical standard.
#[derive(Debug, Clone, Serialize)]
pub struct Standard {
    /// The stable net id, `pflow/<Name>`.
    pub id: String,
    pub title: String,
    /// What it implements: EIP and OpenZeppelin IRIs.
    pub refs: Vec<String>,
    /// Where its parts come from, for people (`docs/standards.md` says
    /// more).
    pub provenance: Vec<String>,
    pub includes: Vec<Include>,
    pub schema: Schema,
    /// Element id to EIP / OpenZeppelin IRIs it realizes.
    pub element_refs: BTreeMap<String, Vec<String>>,
}

impl Standard {
    /// The name half of the id (`ERC20`).
    pub fn name(&self) -> &str {
        self.id.split_once('/').map(|(_, n)| n).unwrap_or(&self.id)
    }

    /// The id of an element of this standard.
    pub fn element(&self, kind: &str, local: &str) -> String {
        format!("{}#{kind}:{local}", self.id)
    }
}

/// Every canonical standard, in a fixed order.
pub fn all() -> Vec<Standard> {
    vec![
        acl_mixins::ownable_standard(),
        acl_mixins::access_control_standard(false),
        acl_mixins::access_control_standard(true),
        tokens::erc20(),
        tokens::erc721(),
        tokens::erc1155(),
        tokens::erc2612(),
        tokens::erc1363(),
        defi::erc4626(),
        tokens::erc4907(),
        tokens::erc5192(),
        defi::erc5725(),
        composite::zkpoll(),
        composite::combined(),
    ]
}

/// The standard with this id (`pflow/ERC20`) or name (`ERC20`).
pub fn get(id: &str) -> Option<Standard> {
    all().into_iter().find(|s| s.id == id || s.name() == id)
}

/// Every element id of a schema under `net_id`, by the scheme in the
/// module doc.
pub fn element_ids(net_id: &str, s: &Schema) -> BTreeSet<String> {
    let id = |kind: &str, local: &str| format!("{net_id}#{kind}:{local}");
    let mut out = BTreeSet::new();
    for st in &s.states {
        out.insert(id("place", &st.id));
    }
    for e in &s.events {
        out.insert(id("event", &e.id));
    }
    for r in &s.roles {
        out.insert(id("role", &r.name));
    }
    for c in &s.constraints {
        out.insert(id("constraint", &c.id));
    }
    for a in &s.actions {
        out.insert(id("transition", &a.id));
        if let Ok(Some(g)) = guard::compile(&a.guard) {
            out.insert(id("guard", &a.id));
            for n in 1..=g.conjuncts().len() {
                out.insert(id("clause", &format!("{}/{n}", a.id)));
            }
        }
        if let Ok(acc) = crate::acl::parse_access(&a.access) {
            if let Some(m) = acc.modifier() {
                out.insert(id("acl", &format!("{}/{m}", a.id)));
            }
        }
        for r in crate::acl::clause_rules(s, a) {
            out.insert(id("acl", &format!("{}/{}", a.id, r.index)));
        }
    }
    for v in &s.views {
        out.insert(id("view", &v.name));
    }
    for i in &s.interfaces {
        out.insert(id("interface", &i.name));
    }
    let mut seen: BTreeMap<(String, String), usize> = BTreeMap::new();
    for a in &s.arcs {
        let k = seen
            .entry((a.source.clone(), a.target.clone()))
            .or_insert(0);
        *k += 1;
        let local = if *k == 1 {
            format!("{}->{}", a.source, a.target)
        } else {
            format!("{}->{}~{k}", a.source, a.target)
        };
        out.insert(id("arc", &local));
    }
    out
}

/// The standards list as JSON: deterministic bytes (keys sorted, two-space
/// indent, one trailing newline), what `testdata/standards.json` holds and
/// what the ontology's extractor reads instead of Rust.
pub fn dump() -> String {
    #[derive(Serialize)]
    struct Doc {
        about: &'static str,
        format: &'static str,
        version: u32,
        standards: Vec<Standard>,
    }
    let doc = Doc {
        about: "The canonical contract standards, pflow_tokenmodel::standards::all(), \
                generated by `cargo run -p pflow-tokenmodel --example standards_dump`. \
                Element ids: <net-id>#<kind>:<local> (docs/standards.md).",
        format: "pflow-standards",
        version: 1,
        standards: all(),
    };
    // Through serde_json::Value, whose objects are sorted maps: HashMap
    // fields (event_bindings) come out in key order.
    let v = serde_json::to_value(&doc).expect("standards serialize");
    let mut s = serde_json::to_string_pretty(&v).expect("standards serialize");
    s.push('\n');
    s
}
