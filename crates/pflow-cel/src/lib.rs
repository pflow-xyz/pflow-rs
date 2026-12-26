//! Validate proposed Petri-net firings, with guards written in CEL (Google's
//! Common Expression Language).
//!
//! **Validation, not execution.** A transaction is a proposed firing: a
//! net, an input marking, a transition, the transaction's bindings and the
//! output marking it claims. [`validate_firing`] only asserts that it is
//! one. It is valid iff
//!
//! - (a) the input marking enables the transition: every normal or read arc
//!   from a token place finds at least its weight, no inhibitor arc finds
//!   its weight, and no token place ends above its capacity;
//! - the caller passes the transition's access modifier (`onlyOwner`,
//!   `onlyRole(R)`), else the violation is `unauthorized`;
//! - (b) the transition's guard, translated to CEL by [`guard_to_cel`],
//!   evaluates to true over the input marking and the bindings;
//! - (c) the proposed output marking equals the input marking plus the
//!   transition's (bound) incidence column.
//!
//! Each failure is a [`Violation`] whose [`Kind`] names the rule broken.
//!
//! The checks and the effect are `pflow_tokenmodel::firing`, the one
//! implementation `pflow_tokenmodel::Runtime` uses too; this crate supplies
//! the guard evaluator ([`Cel`]): the guard (and the access conjunct)
//! translated to CEL text and run on cel-rust.
//!
//! [`initial_marking`] is a pure value: the [`point`] each place picks out
//! of the [`unit`], [`tensor`]ed together, so genesis is not a special case.
//!
//! go-pflow's `cel` package implements the same API with cel-go, and both
//! are held to `testdata/conformance.json`, committed identically in both
//! repos: the same verdicts and, byte for byte, the same CEL text. See
//! `docs/cel-validation.md`.

mod eval;
mod initial;
mod translate;

pub use eval::{activation, eval_cel, Cel};
pub use initial::{initial_marking, point, tensor, unit};
pub use pflow_tokenmodel::firing::value::{ZERO_ADDRESS, ZERO_BYTES32};
pub use pflow_tokenmodel::firing::{Bindings, Kind, Marking, Net, Violation};
pub use translate::{action_access_cel, action_guard_cel, clause_cel, guard_to_cel, TranslateError};

/// `m`'s canonical form: every place of the net present, holding its zero
/// value when `m` does not hold it (an opaque scalar, whose zero value is
/// not known, is left out instead), and within each place every zero entry
/// dropped.
pub fn canonical(net: &Net, m: &Marking) -> Marking {
    pflow_tokenmodel::firing::canonical(&net.schema, m)
}

/// Decides whether firing `transition` with `bindings` takes `marking_in` to
/// `marking_out`: `Ok(())` when the firing is valid, otherwise the first
/// [`Violation`], checking in this order: the proposal is well formed; (a)
/// the transition is enabled; the access modifier; (b) its guard; (c)
/// `marking_out` is `marking_in` plus the transition's effect.
pub fn validate_firing(
    net: &Net,
    marking_in: &Marking,
    transition: &str,
    bindings: &Bindings,
    marking_out: &Marking,
) -> Result<(), Violation> {
    pflow_tokenmodel::firing::validate_firing(net, marking_in, transition, bindings, marking_out, &Cel)
}

/// The output marking a valid firing must propose, in canonical form, or the
/// [`Violation`] that makes any proposal invalid: what a client builds a
/// transaction with, never what a validator trusts.
pub fn propose_firing(
    net: &Net,
    marking_in: &Marking,
    transition: &str,
    bindings: &Bindings,
) -> Result<Marking, Violation> {
    pflow_tokenmodel::firing::propose_firing(net, marking_in, transition, bindings, &Cel)
}

/// Compiles and runs README.md's example as a doctest.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct ReadmeDoctests;
