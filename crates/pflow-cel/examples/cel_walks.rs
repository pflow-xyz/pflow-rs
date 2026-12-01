//! The Rust half of the CEL differential (A10): seeded random walks over
//! `standards::all()`, written as JSON lines for go-pflow's
//! `cel/cmd/celdiff`, which validates each firing with go-pflow's `cel`
//! (cel-go) and requires the same verdict, and the same CEL text for every
//! guard and access conjunct:
//!
//! ```text
//! cargo run -q --release -p pflow-cel --example cel_walks [seeds] | (cd $GO_PFLOW/cel && go run ./cmd/celdiff)
//! ```
//!
//! `make cel-differential` runs it (`GO_PFLOW` defaults to `../go-pflow`).
//! Records: one `{"kind": "net", "net", "value", "guards"}` per standard
//! (the net instantiated with the walks' genesis arguments, and Rust's CEL
//! per transition), then one `{"kind": "firing", "net", "seed", "step",
//! "transition", "bindings", "marking_in", "marking_out", "verdict"}` per
//! walk step, `verdict` being what `pflow_cel::validate_firing` says of the
//! step's marking before and after (`{"valid": true}`, or the violation,
//! place and custom error). Seeds 1..=`seeds` (default 16).

use std::io::Write;

use pflow_cel::{action_access_cel, action_guard_cel, validate_firing, Net};
use pflow_tokenmodel::standards::{self, walk};
use serde_json::{json, Value};

fn main() {
    let seeds: u64 = std::env::args()
        .nth(1)
        .map(|s| s.parse().expect("seeds: a number"))
        .unwrap_or(16);
    let out = std::io::stdout();
    let mut out = std::io::BufWriter::new(out.lock());
    for s in standards::all() {
        let net = Net::new(s.schema.instantiate(&walk::genesis_args()).unwrap());
        let guards: Vec<Value> = net
            .schema
            .actions
            .iter()
            .map(|a| {
                let mut g = json!({"transition": a.id});
                match action_guard_cel(&net.schema, &a.id) {
                    Ok(c) => g["cel"] = json!(c),
                    Err(_) => g["untranslatable"] = json!(true),
                }
                g["access_cel"] = json!(action_access_cel(&net.schema, &a.id).unwrap());
                g
            })
            .collect();
        let rec = json!({"kind": "net", "net": s.id, "value": net, "guards": guards});
        writeln!(out, "{rec}").unwrap();
        for seed in 1..=seeds {
            let mut step = 0;
            walk::walk(&s, seed, walk::steps_for(&s), &mut |_, st| {
                let verdict = match validate_firing(&net, st.before, st.action, st.bindings, st.after) {
                    Ok(()) => json!({"valid": true}),
                    Err(v) if v.error.is_empty() => {
                        json!({"valid": false, "violation": v.kind.as_str(), "at": v.at})
                    }
                    Err(v) => json!({"valid": false, "violation": v.kind.as_str(), "at": v.at, "error": v.error}),
                };
                let rec = json!({
                    "kind": "firing", "net": s.id, "seed": seed, "step": step,
                    "transition": st.action, "bindings": st.bindings,
                    "marking_in": st.before, "marking_out": st.after, "verdict": verdict,
                });
                writeln!(out, "{rec}").unwrap();
                step += 1;
            });
        }
    }
}
