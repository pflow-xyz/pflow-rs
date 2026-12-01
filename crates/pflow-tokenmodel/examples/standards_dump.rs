//! Writes the canonical standards list as JSON, the bytes
//! `testdata/standards.json` holds:
//!
//! ```text
//! cargo run -p pflow-tokenmodel --example standards_dump > crates/pflow-tokenmodel/testdata/standards.json
//! ```
fn main() {
    print!("{}", pflow_tokenmodel::standards::dump());
}
