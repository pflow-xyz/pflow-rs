//! The provenance record every answer carries: which call made it, and what
//! computed it. Port of pflow-xyz `cmd/webserver/mcp_provenance.go`, the same
//! shape and the same size rule:
//!
//! ```text
//! "provenance": {
//!   "call":   {"name": "verify", "arguments": {"net": {"cid": "z…"}, "properties": […]}},
//!   "engine": {"registry": "pflow-rs 0.3.0", "app": "pflow-mcp 0.5.0", "seal_version": 2}
//! }
//! ```
//!
//! An argument too big to repeat is named instead of copied: a net by its CID,
//! anything else over [`ARG_BYTES`] by its size. Sizes are the bytes Go's
//! `json.Marshal` writes, so both servers draw the line at the same place.

use serde_json::{json, Map, Value};

use crate::bundle::text;
use crate::net::go_value;

/// The largest argument the record copies (`provenanceArgBytes`).
pub const ARG_BYTES: usize = 512;
/// The largest net the record seals to name it (`provenanceSealBytes`).
pub const SEAL_BYTES: usize = 256 << 10;
/// The most the record adds to an answer (`mcpProvenanceReserve`), its key
/// (`provenanceKeyBytes`) included.
pub const RESERVE: usize = 2 << 10;
const KEY_BYTES: usize = 16;

fn omitted(bytes: usize) -> Value {
    json!({"omitted": true, "bytes": bytes})
}

/// The CID a net argument seals to; `None` when it does not seal here. What a
/// caller passes to [`record`] unless it already knows the CID, or cannot
/// afford the seal of a large net.
pub fn seal(net: &Map<String, Value>) -> Option<String> {
    Some(crate::cid::identify(net).ok()?["cid"].as_str()?.to_string())
}

/// The record of one answered call. `app` names what ran it, and `cid_of` is
/// asked for the CID of a `net` given as an object; a net it has no answer for
/// is named by its size.
pub fn record(
    tool: &str,
    args: &Value,
    app: &str,
    cid_of: &dyn Fn(&Map<String, Value>) -> Option<String>,
) -> Value {
    let args = go_value(args);
    let empty = Map::new();
    let given = args.as_object().unwrap_or(&empty);
    let mut named = Map::new();
    for (k, v) in given {
        let bytes = text::json(v).len();
        let v = match v {
            Value::Object(net) if k == "net" => (bytes <= SEAL_BYTES)
                .then_some(net)
                .and_then(cid_of)
                .map_or_else(|| omitted(bytes), |cid| json!({"cid": cid})),
            _ if bytes > ARG_BYTES => omitted(bytes),
            v => v.clone(),
        };
        named.insert(k.clone(), v);
    }
    let mut out = json!({
        "call": {"name": tool, "arguments": named},
        "engine": {
            "registry": concat!("pflow-rs ", env!("CARGO_PKG_VERSION")),
            "app": app,
            "seal_version": pflow_tokenmodel::SEAL_VERSION,
        },
    });
    if text::json(&out).len() > RESERVE - KEY_BYTES {
        out["call"]["arguments"] = omitted(text::json(&Value::Object(given.clone())).len());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_net_the_caller_has_no_cid_for_is_named_by_its_size() {
        let net = json!({"@context": "https://pflow.xyz/schema", "places": {}});
        let all = record("cid", &json!({"net": net}), "test", &seal);
        assert!(all["call"]["arguments"]["net"]["cid"].is_string());
        let none = record("cid", &json!({"net": net}), "test", &|_| None);
        assert_eq!(
            none["call"]["arguments"]["net"],
            json!({"omitted": true, "bytes": 51})
        );
        assert_eq!(all["engine"]["seal_version"], 2);
    }
}
