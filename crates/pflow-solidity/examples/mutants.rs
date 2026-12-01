//! Runs the standard emitter's mutant set (`standard::mutants::MUTANTS`):
//!
//!     cargo run --release -p pflow-solidity --example mutants -- <dir>
//!
//! Writes the standards project to `<dir>` (as `verify_standards` does),
//! then for each mutant rewrites `src/<Name>.sol`, runs
//! `forge test --match-path 'test/<Name>.*'` and restores the source. A
//! mutant is killed when that run fails. Exits non-zero if any survives.
//! `make mutants-solidity` runs it (needs forge; `FOUNDRY_SOLC` for a local
//! solc).

use std::process::Command;

use pflow_solidity::standard::{mutants, write_project};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dir = std::path::PathBuf::from(
        std::env::args()
            .nth(1)
            .unwrap_or_else(|| "target/solidity-mutants".into()),
    );
    for sub in ["src", "test", "lib"] {
        let _ = std::fs::remove_dir_all(dir.join(sub));
    }
    write_project(&dir)?;
    let forge = |contract: &str| -> std::io::Result<bool> {
        Ok(Command::new("forge")
            .arg("test")
            .arg("--root")
            .arg(&dir)
            .arg("--match-path")
            .arg(format!("test/{contract}.*"))
            .output()?
            .status
            .success())
    };
    // The unmutated contracts pass, or a kill would mean nothing.
    let mut contracts: Vec<&str> = mutants::MUTANTS.iter().map(|m| m.contract).collect();
    contracts.dedup();
    for c in &contracts {
        if !forge(c)? {
            return Err(format!("{c}: the tests fail without a mutant").into());
        }
    }
    let mut survivors = Vec::new();
    for m in mutants::MUTANTS {
        let path = dir.join("src").join(format!("{}.sol", m.contract));
        let orig = std::fs::read_to_string(&path)?;
        std::fs::write(&path, mutants::apply(&orig, m)?)?;
        let survived = forge(m.contract);
        std::fs::write(&path, &orig)?;
        let survived = survived?;
        println!(
            "{:<40} {:<18} {}",
            m.id,
            m.category,
            if survived { "SURVIVED" } else { "killed" }
        );
        if survived {
            survivors.push(m.id);
        }
    }
    let n = mutants::MUTANTS.len();
    println!("{} of {n} mutants killed", n - survivors.len());
    if !survivors.is_empty() {
        return Err(format!("mutants survived: {survivors:?}").into());
    }
    Ok(())
}
