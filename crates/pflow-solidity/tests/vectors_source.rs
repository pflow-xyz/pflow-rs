//! The conformance vectors this crate compiles in are pflow-cel's.
//!
//! `testdata/conformance.json` is a symlink to
//! `crates/pflow-cel/testdata/conformance.json`, the one committed copy; the
//! link is what lets `cargo package` put the vectors inside this crate. If it
//! is ever replaced by a real file (a checkout without symlink support, a
//! copying tool), that file can drift, and this fails when it does.
//!
//! It reads another crate's file, so it is not in the published package
//! (`exclude` in Cargo.toml). There, `tests/standards.rs` holds the vectors to
//! their sha256.

use pflow_solidity::standard::vectors::CONFORMANCE_JSON;

#[test]
fn the_vectors_are_pflow_cels_file() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../pflow-cel/testdata/conformance.json"
    );
    let source = std::fs::read(path).unwrap_or_else(|e| panic!("read {path}: {e}"));
    // Not assert_eq!: a failure would print both files.
    assert!(
        source == CONFORMANCE_JSON.as_bytes(),
        "crates/pflow-solidity/testdata/conformance.json ({} bytes) is not pflow-cel's \
         ({} bytes): restore the symlink, ln -sf ../../pflow-cel/testdata/conformance.json",
        CONFORMANCE_JSON.len(),
        source.len()
    );
}
