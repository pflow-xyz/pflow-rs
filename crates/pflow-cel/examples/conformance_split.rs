//! Cuts the conformance vectors (`testdata/conformance.json`) into one file
//! per net, for Bazel's per-net targets (`//backends/cel:<Name>_conformance`,
//! `//backends/solidity:<Name>_codegen`; docs/bazel.md), as go-pflow's
//! `cel/internal/vectorsplit` does for its `//cel:conformance_<net>`:
//!
//! ```text
//! conformance_split testdata/conformance.json pflow/ERC20=out/ERC20.json ...
//! ```
//!
//! A slice holds the file's `version`, that one net (under `nets`) and the
//! guards, initial markings, firings, invariants and traces whose `net` is
//! that net, in file order, and the trace bounds (the shared domains and
//! that net's graphs). Nothing else (not `about`), so a slice changes only when its own
//! net's vectors do, and Bazel re-runs only that net's targets. It is
//! written as the whole file is, `serde_json` pretty with sorted keys.
//!
//! It fails unless the nets named are exactly the file's: a net added by
//! `gen_conformance` without a Bazel target (standards/standards.bzl) breaks
//! the build instead of going untested.
use std::collections::BTreeMap;

use serde_json::{json, Map, Value};

const SECTIONS: [&str; 5] = ["guards", "initial_markings", "firings", "invariants", "traces"];

fn main() {
    if let Err(e) = run(std::env::args().skip(1).collect()) {
        eprintln!("conformance_split: {e}");
        std::process::exit(1);
    }
}

fn run(args: Vec<String>) -> Result<(), String> {
    let (input, specs) = args
        .split_first()
        .filter(|(_, s)| !s.is_empty())
        .ok_or("usage: conformance_split FILE NET=OUT...")?;
    let mut outs = BTreeMap::new();
    for s in specs {
        let (net, out) = s
            .split_once('=')
            .filter(|(a, b)| !a.is_empty() && !b.is_empty())
            .ok_or_else(|| format!("bad argument {s:?}: want NET=OUT"))?;
        if outs.insert(net.to_string(), out.to_string()).is_some() {
            return Err(format!("net {net} named twice"));
        }
    }
    let bytes = std::fs::read(input).map_err(|e| format!("{input}: {e}"))?;
    let doc: Value = serde_json::from_slice(&bytes).map_err(|e| format!("{input}: {e}"))?;
    let nets = doc["nets"].as_object().ok_or("no \"nets\" object")?;
    let missing: Vec<_> = nets.keys().filter(|k| !outs.contains_key(*k)).collect();
    let extra: Vec<_> = outs.keys().filter(|k| !nets.contains_key(*k)).collect();
    if !missing.is_empty() || !extra.is_empty() {
        return Err(format!(
            "the nets named differ from the file's: not named {missing:?}, not in the file {extra:?} (update standards/standards.bzl)"
        ));
    }
    for (net, out) in &outs {
        let mut slice = Map::new();
        slice.insert("version".into(), doc["version"].clone());
        slice.insert("nets".into(), json!({ net.as_str(): nets[net] }));
        for section in SECTIONS {
            let entries: Vec<Value> = doc[section]
                .as_array()
                .ok_or_else(|| format!("no {section:?} array"))?
                .iter()
                .filter(|e| e["net"].as_str() == Some(net.as_str()))
                .cloned()
                .collect();
            slice.insert(section.into(), Value::Array(entries));
        }
        // The bounds of the trace exploration: the shared domains, and this
        // net's graphs and refuted invariants (nothing global, so one net's
        // edit moves one slice).
        if let Some(tb) = doc.get("trace_bounds").filter(|v| v.is_object()) {
            let of_net = |key: &str| -> Value {
                Value::Array(
                    tb[key]
                        .as_array()
                        .map(|a| a.iter().filter(|e| e["net"].as_str() == Some(net.as_str())).cloned().collect())
                        .unwrap_or_default(),
                )
            };
            slice.insert(
                "trace_bounds".into(),
                json!({
                    "integer": tb["integer"], "tiers": tb["tiers"],
                    "graphs": of_net("graphs"), "invariants_refuted": of_net("invariants_refuted"),
                }),
            );
        }
        let mut text =
            serde_json::to_string_pretty(&Value::Object(slice)).map_err(|e| e.to_string())?;
        text.push('\n');
        std::fs::write(out, text).map_err(|e| format!("{out}: {e}"))?;
    }
    Ok(())
}
