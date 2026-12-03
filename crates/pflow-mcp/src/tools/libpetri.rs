//! `pflow_libpetri_compose` and `pflow_libpetri_bridge`: composition through
//! libpetri and the pflow <-> libpetri bridge (crate `pflow-libpetri`). Plain
//! Rust over the arguments: no model is called. The verifier witness runs the
//! `z3` executable when it is on `PATH` (or `LIBPETRI_Z3`) and says so when not.

use std::collections::BTreeMap;

use pflow_libpetri::bundle::{bridge_net, compose_bundle, BundleOptions};
use pflow_libpetri::witness::WitnessSpec;
use pflow_libpetri::TimingSpec;
use serde_json::Value;

fn json_arg(what: &str, s: &str) -> Result<Value, String> {
    serde_json::from_str(s).map_err(|e| format!("{what}: not JSON: {e}"))
}

fn timing_arg(s: Option<&str>) -> Result<BTreeMap<String, BTreeMap<String, TimingSpec>>, String> {
    match s {
        None | Some("") => Ok(BTreeMap::new()),
        Some(s) => serde_json::from_str(s).map_err(|e| format!("timing: {e} (want {{part: {{transition: {{kind: window, earliest_ms, latest_ms}}}}}})")),
    }
}

pub fn compose(
    bundle: &str,
    timing: Option<&str>,
    no_witness: bool,
    checks: Option<&str>,
) -> Result<String, String> {
    let bundle = json_arg("bundle", bundle)?;
    let mut opts = BundleOptions {
        no_witness,
        timing: timing_arg(timing)?,
        ..Default::default()
    };
    if let Some(c) = checks.filter(|c| !c.trim().is_empty()) {
        let c = json_arg("checks", c)?;
        opts.witness = Some(WitnessSpec {
            deadlock_free: c["deadlock_free"].as_bool().unwrap_or(false),
            bounds: c["bounds"]
                .as_object()
                .map(|m| {
                    m.iter()
                        .filter_map(|(k, v)| v.as_u64().map(|n| (k.clone(), n as usize)))
                        .collect()
                })
                .unwrap_or_default(),
            mutex: c["mutex"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|g| {
                            g.as_array().map(|g| {
                                g.iter()
                                    .filter_map(|p| p.as_str().map(String::from))
                                    .collect()
                            })
                        })
                        .collect()
                })
                .unwrap_or_default(),
            timeout_ms: c["timeout_ms"].as_u64(),
        });
    }
    let ans = compose_bundle(&bundle, &opts)?;
    serde_json::to_string_pretty(&ans).map_err(|e| e.to_string())
}

pub fn bridge(
    net: &str,
    lenient: bool,
    encode_capacity: bool,
    timing: Option<&str>,
) -> Result<String, String> {
    let net = json_arg("net", net)?;
    let timing: BTreeMap<String, TimingSpec> = match timing {
        None | Some("") => BTreeMap::new(),
        Some(s) => serde_json::from_str(s).map_err(|e| format!("timing: {e}"))?,
    };
    let ans = bridge_net(&net, lenient, encode_capacity, timing)?;
    serde_json::to_string_pretty(&ans).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    const NET: &str = r#"{"@context":"https://pflow.xyz/schema","@type":"PetriNet","@version":"1.1","arcs":[{"@type":"Arrow","weight":[1],"source":"a","target":"t"},{"@type":"Arrow","weight":[1],"source":"t","target":"b"}],"places":{"a":{"@type":"Place","initial":[1],"capacity":[0],"x":1,"y":1,"offsetX":0,"offsetY":0},"b":{"@type":"Place","initial":[0],"capacity":[0],"x":3,"y":1,"offsetX":0,"offsetY":0}},"token":["https://pflow.xyz/tokens/black"],"transitions":{"t":{"@type":"Transition","x":2,"y":1}}}"#;

    #[test]
    fn bridge_reports_an_exact_round_trip() {
        let out: Value = serde_json::from_str(&bridge(NET, false, false, None).unwrap()).unwrap();
        assert_eq!(out["round_trip"]["same_document"], true);
        assert_eq!(out["round_trip"]["same_cid"], true);
        assert_eq!(out["exact"], true);
    }

    #[test]
    fn bridge_names_what_libpetri_cannot_say() {
        let heavy = NET.replacen(
            r#""weight":[1],"source":"t""#,
            r#""weight":[2],"source":"t""#,
            1,
        );
        let e = bridge(&heavy, false, false, None).unwrap_err();
        assert!(e.contains("output weight 2"), "{e}");
    }

    #[test]
    fn compose_rejects_a_non_bundle() {
        assert!(compose("{}", None, true, None).is_err());
        assert!(compose("not json", None, true, None)
            .unwrap_err()
            .contains("not JSON"));
    }
}
