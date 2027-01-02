//! Print the canonical shape, `shape_cid` and `design_cid` of each Shape A file named.
//!
//!     cargo run -q --release -p pflow-canon --example shape -- net.jsonld [...]
//!
//! One JSON object per line: `{"file","shape_cid","design_cid","shape","ms","stats"}`, or
//! `{"file","error"}`.

use std::time::Instant;

fn main() {
    for file in std::env::args().skip(1) {
        let text = std::fs::read_to_string(&file).unwrap_or_else(|e| panic!("{file}: {e}"));
        let doc: serde_json::Value = match serde_json::from_str(&text) {
            Ok(d) => d,
            Err(e) => {
                println!(
                    "{}",
                    serde_json::json!({"file": file, "error": format!("not JSON: {e}")})
                );
                continue;
            }
        };
        let start = Instant::now();
        let out = match pflow_canon::ShapeNet::from_shape_a(&doc) {
            Ok(net) => {
                let (_, st) = net.canonical_order_with_stats();
                let c = net.canonical();
                serde_json::json!({
                    "file": file, "shape_cid": c.shape_cid, "shape": c.shape,
                    "design_cid": pflow_canon::design(&doc).map(|d| d.design_cid).ok(),
                    "ms": start.elapsed().as_secs_f64() * 1000.0,
                    "stats": {"vertices": st.vertices, "nodes": st.nodes, "leaves": st.leaves, "generators": st.generators},
                })
            }
            Err(e) => serde_json::json!({"file": file, "error": e.0}),
        };
        println!("{out}");
    }
}
