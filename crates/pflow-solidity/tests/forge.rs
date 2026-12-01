//! Compiles every generated contract with solc and runs the harness's
//! Foundry tests, through `forge`. Skipped (with a note) when `forge` is
//! not on PATH, unless `PFLOW_SOLIDITY_REQUIRE_FORGE=1`, which CI sets.
//! `make verify` runs the same thing from the command line.

use std::path::PathBuf;
use std::process::Command;

fn forge() -> Option<PathBuf> {
    let required = std::env::var_os("PFLOW_SOLIDITY_REQUIRE_FORGE").is_some();
    let found = std::env::var_os("PATH").and_then(|p| {
        std::env::split_paths(&p)
            .map(|d| d.join("forge"))
            .find(|f| f.is_file())
    });
    match (&found, required) {
        (None, true) => panic!("PFLOW_SOLIDITY_REQUIRE_FORGE is set but forge is not on PATH"),
        (None, false) => {
            eprintln!("forge not on PATH: skipping (install Foundry, or `make verify` in CI)")
        }
        _ => {}
    }
    found
}

#[test]
fn generated_contracts_compile_and_pass_the_nets_tests() {
    let Some(forge) = forge() else { return };
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("solidity-verify");
    let _ = std::fs::remove_dir_all(&dir);
    let schemas: Vec<_> = pflow_tokenmodel::erc::all()
        .into_iter()
        .map(|(_, _, s)| s)
        .collect();
    pflow_solidity::harness::write_project(&dir, &schemas).unwrap();
    // The production variants must compile too.
    for s in &schemas {
        let name = pflow_solidity::codegen::contract_name(&s.name);
        std::fs::write(
            dir.join("src").join(format!("{name}Production.sol")),
            pflow_solidity::generate_production(s).unwrap().replace(
                &format!("contract {name} {{"),
                &format!("contract {name}Production {{"),
            ),
        )
        .unwrap();
    }
    let out = Command::new(&forge)
        .args(["test", "--root"])
        .arg(&dir)
        .output()
        .expect("run forge");
    let text =
        String::from_utf8_lossy(&out.stdout).to_string() + &String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "forge test failed:\n{text}");
    assert!(text.contains("0 failed"), "{text}");
}
