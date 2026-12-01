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
    // `which`: all of the contract's tests, only the conformance traces
    // (v6), or everything but them (the v5 vectors and the differential).
    let forge = |contract: &str, which: u8| -> std::io::Result<bool> {
        let mut c = Command::new("forge");
        c.arg("test").arg("--root").arg(&dir).arg("--match-path");
        match which {
            1 => c.arg(format!("test/{contract}.conformance.t.sol")).args(["--match-test", "test_trace_"]),
            2 => c.arg(format!("test/{contract}.*")).args(["--no-match-test", "test_trace_"]),
            _ => c.arg(format!("test/{contract}.*")),
        };
        Ok(c.output()?.status.success())
    };
    // The unmutated contracts pass, or a kill would mean nothing.
    let mut contracts: Vec<&str> = mutants::MUTANTS.iter().map(|m| m.contract).collect();
    contracts.dedup();
    for c in &contracts {
        if !forge(c, 0)? {
            return Err(format!("{c}: the tests fail without a mutant").into());
        }
    }
    let mut survivors = Vec::new();
    let (mut by_traces, mut by_vectors): (Vec<&str>, Vec<&str>) = (Vec::new(), Vec::new());
    for m in mutants::MUTANTS {
        let path = dir.join("src").join(format!("{}.sol", m.contract));
        let orig = std::fs::read_to_string(&path)?;
        std::fs::write(&path, mutants::apply(&orig, m)?)?;
        let all = forge(m.contract, 0);
        let killed = matches!(all, Ok(false));
        let traces = if killed { forge(m.contract, 1) } else { Ok(true) };
        let vectors = if killed { forge(m.contract, 2) } else { Ok(true) };
        std::fs::write(&path, &orig)?;
        let (all, traces, vectors) = (all?, traces?, vectors?);
        let label = |passes: bool| if passes { "survived" } else { "killed" };
        println!(
            "{:<40} {:<18} {}  (v5 vectors + differential: {}, v6 traces: {})",
            m.id,
            m.category,
            if all { "SURVIVED" } else { "killed" },
            label(vectors),
            label(traces)
        );
        if all {
            survivors.push(m.id);
        }
        if !all && !traces {
            by_traces.push(m.id);
        }
        if !all && !vectors {
            by_vectors.push(m.id);
        }
    }
    let n = mutants::MUTANTS.len();
    println!("{} of {n} mutants killed", n - survivors.len());
    println!(
        "killed by the v6 traces: {} ({}); by the v5 vectors or the differential: {}",
        by_traces.len(),
        by_traces.join(", "),
        by_vectors.len()
    );
    if !survivors.is_empty() {
        return Err(format!("mutants survived: {survivors:?}").into());
    }
    Ok(())
}
