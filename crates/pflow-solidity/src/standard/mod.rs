//! The canonical standards (`pflow_tokenmodel::standards::all()`) as
//! Solidity, with the net's own semantics.
//!
//! [`crate::codegen`] is the go-pflow / bitwrap-io port, held byte for byte
//! to the frozen `erc::` goldens. This module is the other generator: it
//! compiles any token-model net with `pflow_tokenmodel::firing`'s rules, so
//! a contract and pflow-cel's validator answer every conformance vector the
//! same way, and it gives each standard OpenZeppelin's surface:
//!
//! - **Access** is the net's: `Action.access` compiles to OZ's `onlyOwner`
//!   / `onlyRole(role)` (or, when the net checks something first, OZ's
//!   `_checkOwner()` / `_checkRole()` at that point), reverting with
//!   `OwnableUnauthorizedAccount` / `AccessControlUnauthorizedAccount`.
//!   Ownership and roles are the `owner` / `roles` / `roleAdmin` places; a
//!   net that declares neither has no owner. There is no built-in
//!   authority.
//! - **Functions** have the OZ / EIP signature the standard cites
//!   ([`plan::ABI`]); values the guard pins (`current`, `shares`,
//!   `allowanceSpent`, AccessControlEnumerable's slots) are computed, not
//!   passed ([`plan`]).
//! - **Declared bindings** are computed: `now` is `block.timestamp`;
//!   `maxWithdraw` / `maxRedeem` / `vestedAmount` are views over the
//!   places (EIP-4626, EIP-5725); `signatureValid` is `ecrecover` over the
//!   EIP-712 digest of ERC-2612's `Permit`; `receiverAccepted` /
//!   `spenderAccepted` are the receiver hook's magic value, asked after the
//!   effect as OZ asks it; `proofValid` is a verifier contract's answer.
//! - **Guards** run with the net's semantics ([`expr`]): `int64`, errors
//!   as values, CEL's `&&` and `||`. The first clause that does not hold
//!   reverts with the OpenZeppelin error the standard cites for it
//!   (`ERC20InvalidReceiver`), else `PflowGuardFalse(clause)`.
//! - **Every declared event** is declared under its name and signature and
//!   emitted by the transitions that name it, with the net's arguments.
//! - Every other violation kind has its own error (`PflowUnderflow(place)`,
//!   `PflowOverflow(place)`, `PflowInsufficientTokens(place)`, ...).

pub mod expr;
pub mod manifest;
pub mod oz;
pub mod plan;
pub mod project;
mod source;
pub mod vectors;

use std::collections::{BTreeMap, BTreeSet};

use pflow_tokenmodel::standards::Standard;
use pflow_tokenmodel::Schema;

pub use expr::Sol;
pub use plan::{Param, Plan};
pub use source::PFLOW_ERRORS;

/// A generated contract and what the tests and the manifest need to know
/// about it.
#[derive(Debug, Clone)]
pub struct Contract {
    pub name: String,
    /// The net id (`pflow/ERC20`).
    pub net: String,
    pub schema: Schema,
    pub source: String,
    pub plans: Vec<Plan>,
    /// Constructor parameters: the genesis parameters, then any extra (a
    /// verifier's address).
    pub ctor: Vec<Param>,
    pub getters: Vec<Getter>,
    /// Overridable binding hooks (signature, verifier).
    pub hooks: Vec<Hook>,
    /// Places with a member-list index.
    pub indexed: BTreeSet<String>,
    pub capacity: BTreeMap<String, i64>,
}

impl Contract {
    pub fn plan(&self, transition: &str) -> Option<&Plan> {
        self.plans.iter().find(|p| p.transition == transition)
    }
}

/// A view function.
#[derive(Debug, Clone)]
pub struct Getter {
    pub name: String,
    pub place: String,
    pub params: Vec<(String, Sol)>,
    pub ret: Sol,
    /// The OZ API anchor it realizes, if any.
    pub cites: Option<String>,
}

/// An internal virtual function computing a declared binding.
#[derive(Debug, Clone)]
pub struct Hook {
    pub binding: String,
    /// Its parameter list.
    pub decl: String,
    /// The same names as arguments.
    pub args: String,
}

pub(crate) fn plan_sol_of_abi(t: &str) -> Sol {
    plan::sol_of_abi_type(t)
}

/// The contract name of a net id (`pflow/ERC20` -> `ERC20`,
/// `go-pflow/ERC20Token` -> `GoPflowERC20Token`).
pub fn contract_name(net: &str) -> String {
    let (origin, name) = net.split_once('/').unwrap_or(("", net));
    let clean = |s: &str| -> String {
        s.split(|c: char| !c.is_ascii_alphanumeric())
            .filter(|p| !p.is_empty())
            .map(|p| {
                let mut c = p.chars();
                c.next()
                    .map(|f| f.to_ascii_uppercase().to_string() + c.as_str())
                    .unwrap_or_default()
            })
            .collect()
    };
    if origin == "pflow" || origin.is_empty() {
        clean(name)
    } else {
        format!("{}{}", clean(origin), clean(name))
    }
}

/// Compiles `schema` (the net `net`, with element refs `refs` and token
/// capacities `capacity`) to a contract.
pub fn emit(
    net: &str,
    title: &str,
    schema: &Schema,
    refs: &BTreeMap<String, Vec<String>>,
    capacity: &BTreeMap<String, i64>,
) -> Result<Contract, String> {
    let plans = plan::plan(schema, net, refs)?;
    let name = contract_name(net);
    source::Writer {
        s: schema,
        name: &name,
        title,
        net,
        plans: &plans,
        capacity,
        refs,
    }
    .write()
}

/// Compiles a canonical standard.
pub fn emit_standard(std: &Standard) -> Result<Contract, String> {
    emit(
        &std.id,
        &std.title,
        &std.schema,
        &std.element_refs,
        &BTreeMap::new(),
    )
}

/// Every canonical standard, compiled, in list order.
pub fn all() -> Vec<(Standard, Result<Contract, String>)> {
    pflow_tokenmodel::standards::all()
        .into_iter()
        .map(|s| {
            let c = emit_standard(&s);
            (s, c)
        })
        .collect()
}
