//! Writes the Foundry project that holds the canonical standards' contracts
//! to the conformance vectors and to OpenZeppelin 5.1.0:
//!
//!     cargo run -p pflow-solidity --example verify_standards -- <dir>
//!
//! `make verify-solidity` runs it, then `forge test` in `<dir>`.

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dir = std::path::PathBuf::from(
        std::env::args()
            .nth(1)
            .unwrap_or_else(|| "target/solidity-standards".into()),
    );
    let report = pflow_solidity::standard::write_project(&dir)?;
    print!("{report}");
    println!("wrote {}", dir.display());
    Ok(())
}
