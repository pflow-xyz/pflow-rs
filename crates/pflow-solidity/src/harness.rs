//! Validating generated contracts against the net they came from.
//!
//! - [`machine`]: the net as a reference interpreter over typed storage.
//! - [`foundry`]: Foundry tests generated from the net, and a project
//!   writer `make verify` runs `forge test` over.

pub mod foundry;
pub mod machine;

pub use foundry::{scenarios, test_file, write_project, Coverage, Firing, Scenario, Step};
pub use machine::{Call, ConstraintCheck, Emitted, Machine, Outcome, Unmodelled};
