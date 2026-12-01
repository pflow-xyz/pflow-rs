//! The files of the canonical standards' Foundry project that belong to no
//! one standard, for Bazel's `//backends/solidity` (docs/bazel.md):
//!
//! ```text
//! emit_shared --foundry-toml foundry.toml \
//!     --views Views.differential.t.sol --wrappers Wrappers.t.sol
//! ```
//!
//! The same bytes `verify_standards` writes. Per-standard files come from
//! `emit_standard`.
use pflow_solidity::standard::{differential, FOUNDRY_TOML};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() % 2 != 0 || args.is_empty() {
        eprintln!("usage: emit_shared [--foundry-toml P] [--views P] [--wrappers P]");
        std::process::exit(2);
    }
    for kv in args.chunks(2) {
        let text = match kv[0].as_str() {
            "--foundry-toml" => FOUNDRY_TOML.to_string(),
            "--views" => differential::views_tests().1,
            "--wrappers" => differential::wrapper_tests().1,
            k => {
                eprintln!("emit_shared: unknown flag {k}");
                std::process::exit(2);
            }
        };
        if let Err(e) = std::fs::write(&kv[1], text) {
            eprintln!("emit_shared: {}: {e}", kv[1]);
            std::process::exit(1);
        }
    }
}
