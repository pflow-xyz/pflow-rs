//! `shape_cid`: an identity for a pflow net's isomorphism class.
//!
//! A net's `cid` (pflow-xyz `seal-cid.mjs`, `internal/seal`,
//! `pflow_tokenmodel::compute_cid`) hashes the *document*: place and
//! transition ids, labels and coordinates are part of it, so renaming a place
//! gives the same net a new CID. `shape_cid` is additive and leaves `cid`
//! alone. It hashes a canonical form of the net's *shape*: the bipartite
//! place/transition graph with arc weights, initial marking, capacities,
//! inhibitor arcs, guards and the partition of transitions by role, with
//! every name and every coordinate left out. Two nets get the same
//! `shape_cid` exactly when they are isomorphic (up to a SHA-256 collision).
//!
//! The definition, and what it does and does not claim, is
//! `docs/shape-cid.md`. The claim rests on the Lean formalisation in
//! book-pflow-xyz (`proofs/PflowProofs/Tense/Canonical.lean`, layer 8):
//! `FNet.canon_eq_of_iso`, `FNet.canon_eq_iff`, `FNet.cid_eq_iff` and, for
//! why refinement alone is not enough, `wl_not_complete`.
//!
//! [`design_cid`] is the identity in between: names kept, layout and the order
//! of the arcs left out (`docs/design-cid.md`).
//!
//! The pipeline for `shape_cid`:
//!
//! 1. [`ShapeNet::from_shape_a`] reads a Shape A document (the editor's
//!    JSON-LD) into a [`ShapeNet`], names dropped;
//! 2. [`ShapeNet::canonical_order`] (in `search`) computes a canonical
//!    labelling: colour refinement to an equitable partition, then
//!    individualisation-refinement over a search tree, pruned with the
//!    automorphisms it finds (McKay–Piperno, nauty/Traces style, written
//!    here, no graph library);
//! 3. [`ShapeNet::canonical_json`] writes the shape under that labelling as
//!    canonical JSON text, the same canonical JSON pflow-xyz's
//!    `docs/model-identity.md` defines;
//! 4. [`cid_of`] wraps its SHA-256 as a CIDv1 (dag-json codec, sha2-256,
//!    base58btc), the encoding the document CID uses.

mod design;
mod encode;
mod graph;
mod net;
mod search;
mod sha256;

pub use design::{design, design_cid, design_json, Design, DESIGN_VERSION};
pub use encode::{canonical_json_string, cid_of};
pub use net::{ArcDir, Node, ShapeArc, ShapeNet, ShapePlace, ShapeTransition};
pub use search::SearchStats;

/// The version of the shape definition, written into the canonical form as
/// `"v"`. A change to what the shape includes, or to how it is written, is a
/// new version (and a new `shape_cid` for every net).
pub const SHAPE_VERSION: u32 = 1;

/// Why a document has no shape.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error(pub String);

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

pub type Result<T> = std::result::Result<T, Error>;

/// A net's canonical shape and its CID.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Canonical {
    /// The canonical JSON text that is hashed.
    pub shape: String,
    /// `cid_of(shape)`.
    pub shape_cid: String,
}

/// The canonical shape and `shape_cid` of a Shape A document given as JSON
/// text.
pub fn canonicalize_json(json: &str) -> Result<Canonical> {
    let doc: serde_json::Value =
        serde_json::from_str(json).map_err(|e| Error(format!("not JSON: {e}")))?;
    canonicalize(&doc)
}

/// The canonical shape and `shape_cid` of a parsed Shape A document.
pub fn canonicalize(doc: &serde_json::Value) -> Result<Canonical> {
    let net = ShapeNet::from_shape_a(doc)?;
    Ok(net.canonical())
}

/// The `shape_cid` of a Shape A document given as JSON text.
pub fn shape_cid(json: &str) -> Result<String> {
    canonicalize_json(json).map(|c| c.shape_cid)
}

impl ShapeNet {
    /// The canonical form of this net and its CID.
    pub fn canonical(&self) -> Canonical {
        let order = self.canonical_order();
        let shape = self.canonical_json(&order);
        let shape_cid = cid_of(shape.as_bytes());
        Canonical { shape, shape_cid }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn decimals_are_read_exactly() {
        // serde_json without float_roundtrip reads this one ULP off.
        let c = super::canonicalize_json(r#"{"places":{"p":{"initial":[0.47140452079103085]}}}"#).unwrap();
        assert!(c.shape.contains("[[0.47140452079103085],[]]"), "{}", c.shape);
    }
}
