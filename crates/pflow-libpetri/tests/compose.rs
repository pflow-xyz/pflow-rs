//! Composition through libpetri, held to pflow's own flatten (same shape_cid)
//! over the composite goldens, with the libpetri verifier as a witness.

use pflow_libpetri::bundle::{compose_bundle, BundleOptions};
use serde_json::Value;

fn cases() -> Vec<(String, Value)> {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../pflow-hosted/tests/fixtures/composite/composite.json");
    let v: Value = serde_json::from_slice(&std::fs::read(p).unwrap()).unwrap();
    v["cases"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| (c["name"].as_str().unwrap().to_string(), c["bundle"].clone()))
        .collect()
}

const SAME_SHAPE: &[&str] = &[
    "default",
    "queue-chain",
    "saga-queue",
    "light-gate",
    "breaker-bucket",
];
const REFUSED: &[(&str, &str)] = &[
    ("pool-failover", "over its capacity"),
    ("bucket-pool", "over its capacity"),
    (
        "batch-line",
        "complement of its capacity would need an output of weight 2",
    ),
    ("epidemic", "output weight 2"),
];

#[test]
fn composite_goldens_through_libpetri() {
    for (name, bundle) in cases() {
        match compose_bundle(&bundle, &BundleOptions::default()) {
            Ok(ans) => {
                assert!(
                    SAME_SHAPE.contains(&name.as_str()),
                    "{name} composed but was expected to be refused"
                );
                assert_eq!(
                    ans["cross_check"]["same_shape"], true,
                    "{name}: libpetri's composite is a different net from pflow's flatten"
                );
                assert!(ans["cid"].is_string(), "{name}: the composite seals");
                if ans["witness"]["available"] == true {
                    let r = ans["witness"]["results"].as_array().unwrap();
                    assert!(!r.is_empty(), "{name}: witness ran nothing");
                    // Every bound pflow certified is independently proven by libpetri.
                    for x in r
                        .iter()
                        .filter(|x| x["property"].as_str().unwrap().starts_with("bound "))
                    {
                        assert_eq!(x["verdict"], "proven", "{name}: {x}");
                    }
                }
            }
            Err(e) => {
                let want = REFUSED
                    .iter()
                    .find(|(n, _)| *n == name)
                    .unwrap_or_else(|| panic!("{name} refused unexpectedly: {e}"));
                assert!(e.contains(want.1), "{name}: {e}");
            }
        }
    }
}

#[test]
fn event_merges_of_three_and_four_transitions_match_pflow() {
    // 'default' merges three transitions into one, 'breaker-bucket' four.
    for (name, bundle) in cases()
        .into_iter()
        .filter(|(n, _)| n == "default" || n == "breaker-bucket")
    {
        let ans = compose_bundle(&bundle, &BundleOptions::default()).unwrap();
        assert_eq!(ans["cross_check"]["same_shape"], true, "{name}");
        let ops = ans["operators"].to_string();
        assert!(ops.contains("bind_channel"), "{name}: {ops}");
    }
}

#[test]
fn guard_link_becomes_a_libpetri_read_arc() {
    let (_, bundle) = cases()
        .into_iter()
        .find(|(n, _)| n == "light-gate")
        .unwrap();
    let ans = compose_bundle(
        &bundle,
        &BundleOptions {
            no_witness: true,
            ..Default::default()
        },
    )
    .unwrap();
    assert!(ans["operators"].to_string().contains("read arc"));
    // pflow writes a read arc as transition -> place with inhibitTransition.
    let arcs = ans["net"]["arcs"].as_array().unwrap();
    assert!(
        arcs.iter()
            .any(|a| a["inhibitTransition"] == true
                && a["source"].as_str().unwrap().starts_with("q/")),
        "{arcs:?}"
    );
}

#[test]
fn libpetri_time_rides_through_a_composition() {
    use pflow_libpetri::TimingSpec;
    let (_, bundle) = cases()
        .into_iter()
        .find(|(n, _)| n == "queue-chain")
        .unwrap();
    let mut opts = BundleOptions {
        no_witness: true,
        ..Default::default()
    };
    opts.timing.entry("a".into()).or_default().insert(
        "dequeue".into(),
        TimingSpec::Window {
            earliest_ms: 10,
            latest_ms: 90,
        },
    );
    let ans = compose_bundle(&bundle, &opts).unwrap();
    assert_eq!(
        ans["residue"]["timing"]["a/dequeue"],
        serde_json::json!({"kind": "window", "earliest_ms": 10, "latest_ms": 90})
    );
    // The pflow net itself carries no time (there is no timed schema).
    assert!(ans["net"].to_string().find("earliest").is_none());
    // Same structure as without time.
    let plain = compose_bundle(
        &bundle,
        &BundleOptions {
            no_witness: true,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(ans["shape_cid"], plain["shape_cid"]);
}

#[test]
fn conflicting_time_on_an_event_merge_is_refused_by_libpetri() {
    use pflow_libpetri::TimingSpec;
    let (_, bundle) = cases()
        .into_iter()
        .find(|(n, _)| n == "saga-queue")
        .unwrap();
    let mut opts = BundleOptions {
        no_witness: true,
        ..Default::default()
    };
    opts.timing
        .entry("q".into())
        .or_default()
        .insert("dequeue".into(), TimingSpec::Deadline { by_ms: 10 });
    opts.timing
        .entry("pay".into())
        .or_default()
        .insert("do_reserve".into(), TimingSpec::Deadline { by_ms: 99 });
    let e = compose_bundle(&bundle, &opts).unwrap_err();
    assert!(e.contains("refused the composition"), "{e}");
}
