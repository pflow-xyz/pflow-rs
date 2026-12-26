//! The generated catalog's nets, by content ID: pflow-xyz
//! `public/catalog/` as it is, plus the tutorial's syllabus net.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use serde_json::{json, Value};

use super::tutorial;

macro_rules! file {
    ($name:literal) => {
        (
            concat!("catalog/nets/", $name),
            include_str!(concat!("../../vendor/pflow-xyz/nets/", $name)),
        )
    };
}

/// Every net file, under the name `catalog.json` gives it.
const NETS: &[(&str, &str)] = &[
    file!("part-approval.jsonld"),
    file!("part-batcher.jsonld"),
    file!("part-circuit-breaker.jsonld"),
    file!("part-failover.jsonld"),
    file!("part-inventory.jsonld"),
    file!("part-kanban.jsonld"),
    file!("part-mutex.jsonld"),
    file!("part-queue.jsonld"),
    file!("part-resource-pool.jsonld"),
    file!("part-saga.jsonld"),
    file!("part-sir.jsonld"),
    file!("part-token-bucket.jsonld"),
    file!("part-traffic-light.jsonld"),
    file!("teach-breakfast-order.jsonld"),
    file!("teach-coffee-recipe.jsonld"),
    file!("teach-two-philosophers.jsonld"),
    file!("teach-vending-machine.jsonld"),
];

/// CID → file, from `catalog.json`, the index pflow-xyz generates.
fn index() -> &'static BTreeMap<String, String> {
    static INDEX: OnceLock<BTreeMap<String, String>> = OnceLock::new();
    INDEX.get_or_init(|| {
        let cat: Value = serde_json::from_str(include_str!("../../vendor/pflow-xyz/catalog.json"))
            .unwrap_or(Value::Null);
        ["parts", "teaching"]
            .iter()
            .filter_map(|k| cat[*k].as_array())
            .flatten()
            .filter_map(|e| {
                let net = &e["net"];
                Some((
                    net["cid"].as_str()?.to_string(),
                    net["file"].as_str()?.to_string(),
                ))
            })
            .collect()
    })
}

/// A catalog net, or the syllabus, by its CID.
pub(crate) fn net_by_cid(cid: &str) -> Option<Value> {
    if let Some(file) = index().get(cid) {
        let (_, text) = NETS.iter().find(|(name, _)| name == file)?;
        return serde_json::from_str(text).ok();
    }
    let s = &tutorial::state().ok()?.syllabus;
    (s.cid == cid).then(|| s.net(&Default::default()))
}

/// `get`: hosted `pflow_get`, over the nets this package carries. There is no
/// store here, so any other CID is refused with where to ask.
pub(crate) fn get(args: &Value) -> Result<Value, String> {
    let cid = args.get("cid").and_then(Value::as_str).unwrap_or("");
    if cid.is_empty() || cid.contains(['/', '\\', '.']) {
        return Err("cid: a stored net's CID".into());
    }
    match net_by_cid(cid) {
        Some(net) => Ok(json!({"cid": cid, "net": net})),
        None => Err(format!(
            "no net {cid} is in this package: it carries the catalog's nets (net_cid in bundle_parts) and the tutorial's syllabus. pflow_get at https://pflow.xyz/mcp reads the nets stored there"
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every file of the catalog is embedded, and seals to the CID it is under.
    #[test]
    fn a_catalog_cid_reads_as_the_net_that_seals_to_it() {
        assert_eq!(index().len(), NETS.len());
        for cid in index().keys() {
            let out = get(&json!({"cid": cid})).unwrap();
            assert_eq!(
                crate::cid::seal(out["net"].as_object().unwrap()).as_ref(),
                Ok(cid)
            );
        }
        let syllabus = &tutorial::state().unwrap().syllabus;
        let vendored: Value =
            serde_json::from_str(include_str!("../../vendor/pflow-xyz/syllabus.jsonld")).unwrap();
        assert_eq!(get(&json!({"cid": syllabus.cid})).unwrap()["net"], vendored);
        assert!(get(&json!({"cid": "zNotHere"}))
            .unwrap_err()
            .contains("https://pflow.xyz/mcp"));
        assert!(get(&json!({"cid": "../x"})).is_err());
    }
}
