//! Token model schema, snapshot, and runtime execution.

pub mod acl;
pub mod canonical_cid;
pub mod cid;
pub mod erc;
pub mod error;
pub mod firing;
pub mod guard;
pub mod invariants;
pub mod runtime;
pub mod schema;
pub mod shape_a;
pub mod snapshot;
pub mod standards;
pub mod validate;

pub use canonical_cid::{compute_cid, CanonicalCidError, SEAL_VERSION};
pub use error::Error;
pub use runtime::Runtime;
pub use schema::{Action, Arc, ArcType, Constraint, Kind, Schema, State};
pub use shape_a::{seal_shape_a, to_shape_a, to_shape_a_string};
pub use snapshot::{Bindings, BindingsExt, Snapshot};

/// Compiles and runs README.md's example as a doctest.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct ReadmeDoctests;
