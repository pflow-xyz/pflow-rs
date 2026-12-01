//! One canonical standard's Solidity, for Bazel's
//! `//backends/solidity:<Name>_codegen` (docs/bazel.md):
//!
//! ```text
//! emit_standard pflow/ERC20 \
//!     --standard  ERC20.json            # //standards:ERC20, its slice of standards.json
//!     --vectors   ERC20.vectors.json    # its slice of pflow-cel's conformance.json
//!     --sol ERC20.sol --harness ERC20Harness.sol \
//!     --conformance ERC20.conformance.t.sol \
//!     [--differential ERC20.differential.t.sol]
//! ```
//!
//! The files are the ones `verify_standards` writes for that standard into
//! one Foundry project, except the conformance test's header comment, which
//! names the slice rather than the whole file's sha256 (so a new pin on the
//! whole file does not change every standard's test). `--standard` must be
//! what `standards::all()` gives for the id, or it fails: the committed
//! standards.json is the input Bazel tracks. `--differential` must be given
//! exactly for the standards the OpenZeppelin differential covers.
use std::collections::BTreeMap;

use pflow_solidity::standard::{differential, emit, vectors};
use serde_json::Value;

fn main() {
    if let Err(e) = run(std::env::args().skip(1).collect()) {
        eprintln!("emit_standard: {e}");
        std::process::exit(1);
    }
}

fn run(args: Vec<String>) -> Result<(), String> {
    let (id, rest) = args
        .split_first()
        .ok_or("usage: emit_standard ID --flag PATH...")?;
    let mut flags = BTreeMap::new();
    let mut it = rest.iter();
    while let Some(k) = it.next() {
        let v = it.next().ok_or_else(|| format!("{k} needs a value"))?;
        let k = k
            .strip_prefix("--")
            .ok_or_else(|| format!("bad flag {k}"))?;
        flags.insert(k.to_string(), v.clone());
    }
    let need = |k: &str| {
        flags
            .get(k)
            .cloned()
            .ok_or_else(|| format!("missing --{k}"))
    };
    let read = |path: &str| -> Result<Value, String> {
        let bytes = std::fs::read(path).map_err(|e| format!("{path}: {e}"))?;
        serde_json::from_slice(&bytes).map_err(|e| format!("{path}: {e}"))
    };
    let write =
        |path: &str, text: &str| std::fs::write(path, text).map_err(|e| format!("{path}: {e}"));

    let s = pflow_tokenmodel::standards::all()
        .into_iter()
        .find(|s| s.id == *id)
        .ok_or_else(|| format!("{id} is not in standards::all()"))?;
    let committed = read(&need("standard")?)?;
    let want = serde_json::to_value(&s).map_err(|e| e.to_string())?;
    if committed["standard"] != want {
        return Err(format!(
            "{id}: the standards.json slice differs from standards::all(); regenerate testdata/standards.json (standards_dump)"
        ));
    }
    let doc = read(&need("vectors")?)?;
    let c = emit(&s).map_err(|e| format!("{id}: {e}"))?;
    write(&need("sol")?, &c.source)?;
    write(&need("harness")?, &c.harness)?;
    let (test, _) =
        vectors::test_file_in(&c, &doc, &format!("v{}, the {id} slice", doc["version"]));
    write(&need("conformance")?, &test)?;

    let covered = differential::covered().contains(&s.name());
    match (flags.get("differential"), covered) {
        (Some(path), true) => {
            let name = format!("{}.differential.t.sol", s.name());
            let files = differential::test_files().map_err(|e| e.to_string())?;
            let (_, src) = files
                .iter()
                .find(|(n, _)| *n == name)
                .ok_or_else(|| format!("no {name}"))?;
            write(path, src)?;
        }
        (None, false) => {}
        (Some(_), false) => return Err(format!("{id} has no OpenZeppelin differential")),
        (None, true) => {
            return Err(format!(
                "{id} has an OpenZeppelin differential: pass --differential (standards/standards.bzl DIFFERENTIAL)"
            ))
        }
    }
    let rest: Vec<_> = flags
        .keys()
        .filter(|k| {
            ![
                "standard",
                "vectors",
                "sol",
                "harness",
                "conformance",
                "differential",
            ]
            .contains(&k.as_str())
        })
        .collect();
    if !rest.is_empty() {
        return Err(format!("unknown flags {rest:?}"));
    }
    Ok(())
}
