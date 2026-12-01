//! Writes a Foundry project with every ERC example contract and the tests
//! the harness generates from its net: `make verify` runs this, then
//! `forge test` in the project.
//!
//!     cargo run -p pflow-solidity --example verify -- <dir>
//!
//! Also writes `<dir>/production/<Contract>.sol` (no test helpers), which
//! `make verify` compiles too, and prints the harness coverage.

use std::path::PathBuf;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dir = PathBuf::from(
        std::env::args()
            .nth(1)
            .unwrap_or_else(|| "target/solidity-verify".into()),
    );
    let schemas: Vec<_> = pflow_tokenmodel::erc::all()
        .into_iter()
        .map(|(_, _, s)| s)
        .collect();
    let coverage = pflow_solidity::harness::write_project(&dir, &schemas)?;
    let prod = dir.join("production");
    std::fs::create_dir_all(&prod)?;
    for s in &schemas {
        let name = pflow_solidity::codegen::contract_name(&s.name);
        if let Ok(sol) = pflow_solidity::generate_production(s) {
            std::fs::write(prod.join(format!("{name}.sol")), sol)?;
        }
    }
    for c in &coverage {
        let list = |v: Vec<&str>| {
            if v.is_empty() {
                "-".to_string()
            } else {
                v.join(",")
            }
        };
        println!(
            "{:<14} fires {:>2}  rejects {:>2}  untested {:<28} constraints broken {}",
            c.contract,
            c.fires.len(),
            c.rejects.len(),
            list(c.skipped.iter().map(|(a, _)| a.as_str()).collect()),
            list(c.violations.iter().map(String::as_str).collect()),
        );
    }
    println!("wrote {}", dir.display());
    Ok(())
}
