//! What pflow.xyz/mcp's learning tools need beyond the engines: the catalog
//! joined to the pflow ontology ([`ontology`], [`catalog`]), the placement
//! table ([`place`]), the tutorial as nets ([`syllabus`], [`tutorial`]) and
//! the provenance record ([`provenance`]); and what the server says around an
//! engine's answer ([`answer`]): the same in plain words ([`plain`]), the terms
//! it uses, and a net read back ([`readback`]).
//!
//! Everything a person reads is data vendored from pflow-xyz under
//! `vendor/pflow-xyz/` and held by `pflow-xyz-tutorial.lock`: the ontology's
//! part, lesson and glossary terms (`catalog.nt`), the catalog and its nets,
//! what pflow offers (`status.json`, for [`guards`]), the placement table, the plain-words table (`plain-answers.json`) and the
//! lessons' wording (`tutorial_lessons.json`, which a pflow-xyz test writes
//! from the server's own Go tables and refuses when it is stale). Nothing here is a second copy to edit: change it in pflow-xyz
//! and sync. What is code here is the mechanism, and the server's sentences
//! that have a value in the middle of them; `tests/learn.rs` holds both to
//! answers recorded from the server.
//!
//! Behind the `learn` feature so the CID-checked engine (pflow-engine) does
//! not carry it.

pub(crate) mod answer;
pub(crate) mod catalog;
pub(crate) mod engines;
pub(crate) mod guards;
pub(crate) mod lean;
pub mod ontology;
pub mod place;
pub(crate) mod plain;
pub mod provenance;
pub(crate) mod readback;
pub mod syllabus;
pub(crate) mod tutorial;
