//! The canonical contract standards (`pflow_tokenmodel::standards::all()`)
//! as Solidity contracts that behave as OpenZeppelin 5.x does.
//!
//! This is a separate emitter from [`crate::codegen`], which stays the
//! go-pflow / bitwrap port that the frozen `erc::` goldens hold
//! (`tests/parity.rs`). The canonical nets say more than those templates
//! could: access modifiers, roles, declared bindings, structs, batch arcs,
//! genesis parameters and custom errors, and this emitter reads all of it.
//! Nothing here is keyed on a contract's name; what a standard is comes
//! from its net.
//!
//! For each transition `t` a contract has:
//!
//! - `t(...)`, public, with the standard's ABI ([`plan::SIGS`]: OZ's
//!   `transfer(to, value) returns (bool)`, `grantRole(role, account)`,
//!   ...). It derives the arguments the net pins with its guard
//!   ([`plan::Derivation`]), computes the declared bindings (`clock` is
//!   `block.timestamp`, `view` an internal view over storage, `signature`
//!   EIP-712 + `ecrecover`, `verifier` a call to `pflowVerifier`), fires
//!   the net, then calls the receiver hook a `callback` binding names and
//!   checks the clauses that read its answer;
//! - `_pflow_t(caller, ...)`, internal: the firing, in the order
//!   `pflow_tokenmodel::firing` checks it: token enablement, the access
//!   modifier (OZ's `OwnableUnauthorizedAccount` /
//!   `AccessControlUnauthorizedAccount`), each guard clause as written
//!   (`PflowGuardFalse(n)`, or OZ's error for the two clauses OZ names:
//!   `OwnableInvalidOwner`, `AccessControlBadConfirmation`), then the
//!   effect (inputs, then outputs, in arc order, with the firing rule's
//!   `int64` bounds: `PflowUnderflow`, `PflowOverflow`) and the declared
//!   event.
//!
//! The `<Name>Harness` contract ([`Contract::harness`]) exposes each
//! `_pflow_t` with every argument explicit and a setter per place, so the
//! conformance vectors can load a marking and fire any transition
//! ([`vectors`]).

pub mod differential;
mod emit;
pub mod expr;
pub mod manifest;
pub mod mutants;
pub mod plan;
pub mod traces;
pub mod vectors;

use std::collections::BTreeSet;

use pflow_tokenmodel::standards::Standard;
use pflow_tokenmodel::Schema;

pub use emit::{addr_lit, bytes32_lit};

/// Why a net cannot be emitted.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EmitError {
    #[error("action {action}: {message}")]
    Action { action: String, message: String },
    #[error("{0}")]
    Unsupported(String),
}

/// What the contract source realizes for one net element.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Realization {
    /// The element id, `<net>#<kind>:<local>`.
    pub element: String,
    /// `solidity.function`, `solidity.revert`, `solidity.statement`, ...
    pub artifact_kind: String,
    /// `<Contract>.<member>`.
    pub symbol: String,
    /// The line(s) of source, as emitted.
    pub text: Option<String>,
}

/// One emitted contract.
#[derive(Debug, Clone)]
pub struct Contract {
    /// The net id (`pflow/ERC20`).
    pub net: String,
    /// The contract name (`ERC20`).
    pub name: String,
    /// `src/<name>.sol`.
    pub source: String,
    /// `test/<name>Harness.sol`: the conformance harness.
    pub harness: String,
    pub plans: Vec<plan::ActionPlan>,
    /// Places the contract keeps an inverse index for.
    pub inverse: BTreeSet<String>,
    pub realizations: Vec<Realization>,
    /// Constructor parameters `(name, type)`: the genesis parameters, then
    /// `verifier` when a transition has a verifier binding.
    pub constructor: Vec<(String, String)>,
}

impl Contract {
    pub fn plan(&self, action: &str) -> Option<&plan::ActionPlan> {
        self.plans.iter().find(|p| p.action == action)
    }
}

/// The contract for one canonical standard.
pub fn emit(s: &Standard) -> Result<Contract, EmitError> {
    emit_schema(&s.id, &s.schema, s.name(), &s.title)
}

/// The contract for a net `schema` with id `net`, named `name`.
pub fn emit_schema(
    net: &str,
    schema: &Schema,
    name: &str,
    title: &str,
) -> Result<Contract, EmitError> {
    emit::Gen::new(net, schema, name)?.generate(title)
}

/// Every canonical standard's contract, in `standards::all()` order.
pub fn emit_all() -> Vec<(Standard, Result<Contract, EmitError>)> {
    pflow_tokenmodel::standards::all()
        .into_iter()
        .map(|s| {
            let c = emit(&s);
            (s, c)
        })
        .collect()
}

/// `foundry.toml` of the verification project. solc is pinned; `forge`
/// downloads it (or set `FOUNDRY_SOLC` to a local 0.8.28).
pub const FOUNDRY_TOML: &str = "[profile.default]\nsrc = \"src\"\ntest = \"test\"\nout = \"out\"\ncache_path = \"cache\"\nlibs = [\"lib\"]\nsolc_version = \"0.8.28\"\noptimizer = true\noptimizer_runs = 200\nremappings = [\"@openzeppelin/contracts/=lib/openzeppelin-contracts/contracts/\"]\n\n[lint]\nlint_on_build = false\n";

/// Writes the Foundry project for every canonical standard into `dir`:
/// `src/<Name>.sol`, `test/<Name>Harness.sol`, `test/<Name>.conformance.t.sol`,
/// the OpenZeppelin differential tests and the vendored OpenZeppelin
/// sources they need. Returns a report, one line per standard.
pub fn write_project(dir: &std::path::Path) -> Result<String, Box<dyn std::error::Error>> {
    use std::fmt::Write as _;
    std::fs::create_dir_all(dir.join("src"))?;
    std::fs::create_dir_all(dir.join("test"))?;
    std::fs::write(dir.join("foundry.toml"), FOUNDRY_TOML)?;
    differential::write_vendor(dir)?;
    let mut report = String::new();
    for (s, c) in emit_all() {
        let c = c.map_err(|e| format!("{}: {e}", s.id))?;
        std::fs::write(dir.join("src").join(format!("{}.sol", c.name)), &c.source)?;
        std::fs::write(
            dir.join("test").join(format!("{}Harness.sol", c.name)),
            &c.harness,
        )?;
        let (t, plans) = vectors::test_file(&c);
        std::fs::write(
            dir.join("test")
                .join(format!("{}.conformance.t.sol", c.name)),
            t,
        )?;
        let (a, k, i) = vectors::tally(&plans);
        let _ = writeln!(
            report,
            "{:<30} {:>2} transitions  vectors {:>3}: {a} agree, {k} known disagreements, {i} not a contract call",
            s.id,
            c.plans.len(),
            plans.len()
        );
    }
    for (name, src) in differential::test_files()? {
        std::fs::write(dir.join("test").join(name), src)?;
    }
    let (name, src) = differential::wrapper_tests();
    std::fs::write(dir.join("test").join(name), src)?;
    let (name, src) = differential::views_tests();
    std::fs::write(dir.join("test").join(name), src)?;
    Ok(report)
}
