//! Cuts `testdata/standards.json` into one file per standard, for Bazel's
//! `//standards:<Name>` targets (standards/BUILD.bazel, docs/bazel.md):
//!
//! ```text
//! standards_split testdata/standards.json pflow/ERC20=out/ERC20.json ...
//! ```
//!
//! A slice holds the file's `format` and `version` and that one standard,
//! nothing else (not `about`), so it changes only when its own standard
//! does and Bazel re-runs only what depends on it. It is written as the
//! whole file is, `serde_json` pretty with sorted keys.
//!
//! It fails unless the ids named are exactly the file's: a standard added to
//! `standards::all()` without a Bazel target (standards/standards.bzl), or a
//! target whose standard is gone, breaks the build instead of going
//! unverified.
use std::collections::BTreeMap;

use serde_json::{json, Value};

fn main() {
    if let Err(e) = run(std::env::args().skip(1).collect()) {
        eprintln!("standards_split: {e}");
        std::process::exit(1);
    }
}

fn run(args: Vec<String>) -> Result<(), String> {
    let (input, specs) = args
        .split_first()
        .filter(|(_, s)| !s.is_empty())
        .ok_or("usage: standards_split FILE ID=OUT...")?;
    let mut outs = BTreeMap::new();
    for s in specs {
        let (id, out) = s
            .split_once('=')
            .filter(|(a, b)| !a.is_empty() && !b.is_empty())
            .ok_or_else(|| format!("bad argument {s:?}: want ID=OUT"))?;
        if outs.insert(id.to_string(), out.to_string()).is_some() {
            return Err(format!("{id} named twice"));
        }
    }
    let bytes = std::fs::read(input).map_err(|e| format!("{input}: {e}"))?;
    let doc: Value = serde_json::from_slice(&bytes).map_err(|e| format!("{input}: {e}"))?;
    let standards = doc["standards"]
        .as_array()
        .ok_or("no \"standards\" array")?;
    let mut by_id = BTreeMap::new();
    for s in standards {
        let id = s["id"].as_str().ok_or("a standard without an id")?;
        by_id.insert(id.to_string(), s);
    }
    let missing: Vec<_> = by_id.keys().filter(|k| !outs.contains_key(*k)).collect();
    let extra: Vec<_> = outs.keys().filter(|k| !by_id.contains_key(*k)).collect();
    if !missing.is_empty() || !extra.is_empty() {
        return Err(format!(
            "the standards named differ from the file's: not named {missing:?}, not in the file {extra:?} (update standards/standards.bzl)"
        ));
    }
    for (id, out) in &outs {
        let slice = json!({
            "format": doc["format"],
            "version": doc["version"],
            "standard": by_id[id],
        });
        let mut text = serde_json::to_string_pretty(&slice).map_err(|e| e.to_string())?;
        text.push('\n');
        std::fs::write(out, text).map_err(|e| format!("{out}: {e}"))?;
    }
    Ok(())
}
