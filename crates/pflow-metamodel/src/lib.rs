//! Shape B `Model` (places, transitions, arcs, stages, schedules,
//! parameters) and the shared firing rule, ported from go-pflow's
//! `metamodel` package.
//!
//! This is the one home for the firing rule (ROADMAP.md ground rule 4):
//! every engine — SSA, state machine, workflow, token runtime — is meant to
//! route enablement and firing through [`Model::enabled`] and
//! [`Model::fire`] rather than reimplementing any part of it.

pub mod access;
pub mod bits;
pub mod book;
pub mod error;
pub mod filter;
pub mod firing;
pub mod game;
pub mod indexed;
mod memo;
pub mod order;
pub mod parameters;
pub mod plan;
pub mod root;
pub mod schedule;
pub mod schema;
pub mod stages;

pub use access::AccessControl;
pub use bits::BitModel;
pub use book::Book;
pub use error::{Error, Result};
pub use filter::Filter;
pub use firing::{ArcRef, Marking};
pub use indexed::{Enabled, IndexedModel, TransitionSet};
pub use order::{Chain, Piece};
pub use plan::SearchPlan;
pub use root::Estimate;
pub use schedule::RateSegment;
pub use schema::{
    AccessRule, Arc, ArcType, AssertedClass, Binding, Constraint, ControlGroup, Disruption, Event,
    EventField, FieldOption, Model, Parameter, ParameterArc, Place, Player, Presentation, Role,
    Simulation, SolverConfig, StateKind, Transition, TransitionField, ViewDecl,
};
pub use stages::StageExpansion;

/// Compiles and runs README.md's example as a doctest.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct ReadmeDoctests;
