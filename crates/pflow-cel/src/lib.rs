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
//! - (b) the transition's guard, translated to CEL by [`guard_to_cel`],
//!   evaluates to true over the input marking and the bindings;
//! - (c) the proposed output marking equals the input marking plus the
//!   transition's (bound) incidence column.
//!
//! Each failure is a [`Violation`] whose [`Kind`] names the rule broken.
//!
//! [`initial_marking`] is a pure value: the [`point`] each place picks out
//! of the [`unit`], [`tensor`]ed together, so genesis is not a special case.
//!
//! The guard AST is pflow-tokenmodel's `guard::Node` (go-pflow's
//! `tokenmodel/guard`), the one the contract backends translate. go-pflow's
//! `cel` package implements the same API with cel-go, and both are held to
//! `testdata/conformance.json`, committed identically in both repos: the same
//! verdicts and, byte for byte, the same CEL text. See
//! `docs/cel-validation.md`.

mod eval;
mod initial;
mod marking;
mod translate;
mod types;
mod validate;

pub use eval::{activation, eval_cel};
pub use initial::{initial_marking, point, tensor, unit};
pub use marking::{canonical, Bindings, Marking, Net};
pub use translate::{action_guard_cel, guard_to_cel, TranslateError};
pub use types::ZERO_ADDRESS;
pub use validate::{propose_firing, validate_firing};

/// The rule a proposed firing breaks. [`Kind::as_str`] is the name the
/// conformance vectors use, shared with go-pflow.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    // The proposal itself.
    UnknownTransition,
    MalformedMarking,
    MalformedBindings,
    BindingShadowsState,
    // (a) enablement.
    InsufficientTokens,
    Inhibited,
    CapacityExceeded,
    // (b) the guard.
    GuardUntranslatable,
    GuardError,
    GuardFalse,
    // (c) the effect.
    MissingBinding,
    UnsupportedArc,
    Underflow,
    Overflow,
    MarkingMismatch,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::UnknownTransition => "unknown_transition",
            Kind::MalformedMarking => "malformed_marking",
            Kind::MalformedBindings => "malformed_bindings",
            Kind::BindingShadowsState => "binding_shadows_state",
            Kind::InsufficientTokens => "insufficient_tokens",
            Kind::Inhibited => "inhibited",
            Kind::CapacityExceeded => "capacity_exceeded",
            Kind::GuardUntranslatable => "guard_untranslatable",
            Kind::GuardError => "guard_error",
            Kind::GuardFalse => "guard_false",
            Kind::MissingBinding => "missing_binding",
            Kind::UnsupportedArc => "unsupported_arc",
            Kind::Underflow => "underflow",
            Kind::Overflow => "overflow",
            Kind::MarkingMismatch => "marking_mismatch",
        }
    }
}

impl std::fmt::Display for Kind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Why a proposed firing is not valid. `at` names the place (or, for a
/// binding kind, the binding; for a guard kind, the transition) the rule
/// failed at; `detail` is for people and differs between implementations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Violation {
    pub kind: Kind,
    pub at: String,
    pub detail: String,
}

impl Violation {
    pub fn new(kind: Kind, at: impl Into<String>, detail: impl Into<String>) -> Self {
        Violation {
            kind,
            at: at.into(),
            detail: detail.into(),
        }
    }
}

impl std::fmt::Display for Violation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.kind.as_str())?;
        if !self.at.is_empty() {
            write!(f, " at {}", self.at)?;
        }
        if !self.detail.is_empty() {
            write!(f, ": {}", self.detail)?;
        }
        Ok(())
    }
}

impl std::error::Error for Violation {}
