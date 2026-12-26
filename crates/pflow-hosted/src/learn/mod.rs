//! What pflow.xyz/mcp's learning tools need beyond the engines: the catalog
//! joined to the pflow ontology ([`ontology`], [`catalog`]), the placement
//! table ([`place`]), the tutorial as a net ([`syllabus`], [`tutorial`]) and
//! the provenance record ([`provenance`]).
//!
//! Everything a person reads is data vendored from pflow-xyz under
//! `vendor/pflow-xyz/` and held by `pflow-xyz-tutorial.lock`: the ontology's
//! part and lesson terms (`catalog.nt`), the catalog and its nets, the
//! placement table and the lessons' wording (`tutorial_lessons.json`, which a
//! pflow-xyz test writes from the server's own Go tables and refuses when it
//! is stale). Nothing here is a second copy to edit: change it in pflow-xyz
//! and sync. What is code here is the mechanism, and the server's sentences
//! that have a value in the middle of them; `tests/learn.rs` holds both to
//! answers recorded from the server.
//!
//! Behind the `learn` feature so the CID-checked engine (pflow-engine) does
//! not carry it.

pub(crate) mod catalog;
pub(crate) mod engines;
pub mod ontology;
pub mod place;
pub mod provenance;
pub mod syllabus;
pub(crate) mod tutorial;
