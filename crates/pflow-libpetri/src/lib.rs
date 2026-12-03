//! pflow.xyz nets and libpetri nets, bridged without loss; composition through
//! libpetri; its verifier as a second witness. See `docs/PFLOW.md` in the
//! libpetri fork and this crate's tests.

pub mod bridge;
pub mod bundle;
pub mod capacity;
pub mod compose;
pub mod witness;

pub use bridge::{
    from_libpetri, to_libpetri, to_pflow, Bridged, Options, Residue, TimingSpec, Unrepresentable,
};
pub use capacity::encode_capacity;
pub use compose::{compose, ComposeOptions, Composite, Link, PartIn};
