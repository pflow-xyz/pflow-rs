//! Writes the canonical standards' Foundry project (contracts, conformance
//! vector tests, OpenZeppelin differential tests) and prints the parity
//! report: `make verify-solidity` runs this, then `forge test` in it.
//!
//!     cargo run -p pflow-solidity --example verify_standards -- <dir> [conformance.json]
use std::path::PathBuf;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let dir = PathBuf::from(args.next().unwrap_or_else(|| "target/solidity-standards".into()));
    let vectors = args.next().unwrap_or_else(|| {
        concat!(env!("CARGO_MANIFEST_DIR"), "/../pflow-cel/testdata/conformance.json").into()
    });
    let doc: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&vectors)?)?;
    let reports = pflow_solidity::standard::project::write_project(&dir, &doc, 3)?;
    for r in &reports {
        let run = r.run().count();
        let agree = r.run().filter(|c| c.test.as_ref().map(|t| t.agrees).unwrap_or(false)).count();
        let na = r.not_applicable().count();
        let t = r.contract.as_ref().map(|c| c.plans.len()).unwrap_or(0);
        let gen = r.contract.as_ref().map(|c| c.plans.iter().filter(|p| p.unsupported.is_none()).count()).unwrap_or(0);
        println!("{:<32} transitions {gen:>2}/{t:<2} vectors run {run:>3} agree {agree:>3} n/a {na:>3} {}", r.net, r.refused.clone().unwrap_or_default());
        for (c, d) in r.disagreements() {
            println!("    DISAGREE {} {}: {d}", c.vector.suite, c.vector.name);
        }
        if std::env::var_os("VERBOSE").is_some() {
            for (c, e) in r.not_applicable() {
                println!("    n/a {} {}: {e}", c.vector.suite, c.vector.name);
            }
        }
    }
    println!("wrote {}", dir.display());
    Ok(())
}
