//! ODE solvers for Petri net simulation using mass-action kinetics.

pub mod equilibrium;
pub mod game;
pub mod implicit;
pub mod methods;
pub mod ode;
pub mod ssa;
pub mod stochastic;

pub use equilibrium::{
    find_equilibrium, find_equilibrium_accurate, find_equilibrium_fast, is_equilibrium,
    solve_until_equilibrium, EquilibriumOptions, EquilibriumResult, OptionPair,
};
pub use methods::Solver;
pub use ode::{
    copy_state, solve, ContextualArc, ContextualArcError, ContextualArcs, ODEFunc, Options,
    Problem, Solution,
};
pub use ssa::{
    simulate as simulate_ssa, ArcKind, SsaArc, SsaModel, SsaOptions, SsaPlace, SsaResult,
    SsaTransition,
};

/// Compiles and runs README.md's example as a doctest.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct ReadmeDoctests;
