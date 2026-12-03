//! pflow net -> libpetri -> pflow net is the same document: same JSON value,
//! same CID, same shape_cid. Over the pflow-hosted fixture corpus; a net the
//! bridge refuses must be refused with a reason naming the feature.

use pflow_libpetri::{to_libpetri, to_pflow, Options};
use serde_json::{json, Value};
use std::path::Path;

fn cid(doc: &Value) -> String {
    pflow_hosted::call("cid", &json!({ "net": doc }))
        .map(|v| v["cid"].as_str().unwrap().to_string())
        .unwrap_or_else(|e| format!("err:{e}"))
}
fn shape(doc: &Value) -> String {
    pflow_canon::shape_cid(&doc.to_string()).unwrap_or_else(|e| format!("err:{e}"))
}

fn corpus() -> Vec<(String, Value)> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../pflow-hosted/tests/fixtures/nets");
    let mut out = vec![];
    for e in std::fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        if matches!(
            p.extension().and_then(|x| x.to_str()),
            Some("json" | "jsonld")
        ) {
            let v: Value = serde_json::from_slice(&std::fs::read(&p).unwrap()).unwrap();
            if v.get("places").map_or(false, Value::is_object) {
                out.push((p.file_name().unwrap().to_string_lossy().into_owned(), v));
            }
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

#[test]
fn corpus_round_trips_or_is_refused_with_a_reason() {
    let (mut ok, mut refused) = (0, vec![]);
    for (name, doc) in corpus() {
        for lenient in [false, true] {
            let opts = Options {
                lenient,
                ..Default::default()
            };
            match to_libpetri(&doc, &opts) {
                Ok(b) => {
                    let back = to_pflow(&b).unwrap_or_else(|e| panic!("{name}: {e}"));
                    assert_eq!(
                        back, doc,
                        "{name} (lenient={lenient}): document differs after the round trip"
                    );
                    assert_eq!(cid(&back), cid(&doc), "{name}: cid");
                    assert_eq!(shape(&back), shape(&doc), "{name}: shape_cid");
                    if !lenient {
                        ok += 1;
                    }
                }
                Err(e) => {
                    assert!(!e.0.is_empty());
                    if !lenient {
                        refused.push((name.clone(), e.0));
                    }
                }
            }
        }
    }
    eprintln!("round-tripped {ok}, refused {}", refused.len());
    for (n, why) in &refused {
        eprintln!("  refused {n}: {}", why[0]);
    }
    assert!(ok >= 1, "no corpus net round-trips");
}

fn net(places: Value, transitions: Value, arcs: Value) -> Value {
    json!({
        "@context": "https://pflow.xyz/schema", "@type": "PetriNet", "@version": "1.1",
        "token": ["https://pflow.xyz/tokens/black"],
        "places": places, "transitions": transitions, "arcs": arcs
    })
}
fn p(x: i64, init: i64) -> Value {
    json!({"@type": "Place", "x": x, "y": 80, "initial": [init], "capacity": [0], "offset": 0})
}
fn t(x: i64) -> Value {
    json!({"@type": "Transition", "role": "default", "x": x, "y": 200})
}
fn a(s: &str, d: &str, w: i64, inh: bool) -> Value {
    json!({"@type": "Arrow", "source": s, "target": d, "weight": [w], "inhibitTransition": inh})
}

/// A net that uses every arc kind libpetri can say: weighted input, plain
/// output, inhibitor, read, fork output.
fn rich() -> Value {
    net(
        json!({"a": p(100, 3), "b": p(300, 0), "c": p(500, 0), "gate": p(300, 1), "stop": p(100, 0)}),
        json!({"go": t(200), "fork": t(400)}),
        json!([
            a("a", "go", 2, false),
            a("go", "b", 1, false),
            a("stop", "go", 1, true),
            a("gate", "fork", 1, true),
            a("fork", "gate", 1, true),
            a("b", "fork", 1, false),
            a("fork", "c", 1, false),
            a("fork", "a", 1, false)
        ]),
    )
}

#[test]
fn every_representable_arc_kind_round_trips() {
    // The `gate` pair: place->t inhibitor and t->place read, on the same place.
    let doc = rich();
    let b = to_libpetri(&doc, &Options::default()).unwrap_or_else(|e| panic!("{e}"));
    let go = b
        .net
        .transitions()
        .iter()
        .find(|t| t.name() == "go")
        .unwrap();
    assert_eq!(
        go.inhibitors().len(),
        1,
        "inhibitor arc maps to a libpetri inhibitor"
    );
    let fork = b
        .net
        .transitions()
        .iter()
        .find(|t| t.name() == "fork")
        .unwrap();
    assert_eq!(
        fork.reads().len(),
        1,
        "t->place inhibitTransition maps to a libpetri read arc"
    );
    assert_eq!(b.marking.get("a"), Some(&3));
    let back = to_pflow(&b).unwrap();
    assert_eq!(back, doc);
    assert_eq!(cid(&back), cid(&doc));
    assert_eq!(shape(&back), shape(&doc));
}

#[test]
fn structure_is_read_from_the_libpetri_net_not_from_the_residue() {
    let doc = rich();
    let mut b = to_libpetri(&doc, &Options::default()).unwrap();
    b.marking.insert("a".into(), 7);
    let back = to_pflow(&b).unwrap();
    assert_eq!(back["places"]["a"]["initial"], json!([7]));
    assert_ne!(cid(&back), cid(&doc));
    // Only that place changed.
    let mut expect = doc.clone();
    expect["places"]["a"]["initial"] = json!([7]);
    assert_eq!(back, expect);
}

#[test]
fn what_libpetri_cannot_say_is_refused_naming_it() {
    let cases: Vec<(&str, Value, &str)> = vec![
        (
            "output weight",
            net(
                json!({"a": p(1, 1), "b": p(2, 0)}),
                json!({"t": t(3)}),
                json!([a("a", "t", 1, false), a("t", "b", 2, false)]),
            ),
            "output weight 2",
        ),
        (
            "inhibitor threshold",
            net(
                json!({"a": p(1, 1)}),
                json!({"t": t(3)}),
                json!([a("a", "t", 3, true)]),
            ),
            "threshold 3",
        ),
        (
            "capacity",
            net(
                json!({"a": {"initial": [1], "capacity": [4], "x": 1, "y": 1}}),
                json!({"t": t(3)}),
                json!([a("a", "t", 1, false)]),
            ),
            "capacity 4",
        ),
        (
            "fractional marking",
            net(
                json!({"a": {"initial": [1.5], "x": 1, "y": 1}}),
                json!({"t": t(3)}),
                json!([a("a", "t", 1, false)]),
            ),
            "not a whole token count",
        ),
        (
            "guard",
            net(
                json!({"a": p(1, 1)}),
                json!({"t": {"role": "x", "guard": "a >= 1", "x": 1, "y": 1}}),
                json!([a("a", "t", 1, false)]),
            ),
            "guard",
        ),
        (
            "consume and read",
            net(
                json!({"a": p(1, 1)}),
                json!({"t": t(3)}),
                json!([a("a", "t", 1, false), a("t", "a", 1, true)]),
            ),
            "EXEC-012",
        ),
    ];
    for (what, doc, needle) in cases {
        let e = to_libpetri(&doc, &Options::default()).expect_err(what);
        assert!(e.0.iter().any(|m| m.contains(needle)), "{what}: {e}");
    }
    // Capacity and guard can be let through as a flagged approximation.
    let cap = net(
        json!({"a": {"initial": [1], "capacity": [4], "x": 1, "y": 1}}),
        json!({"t": t(3)}),
        json!([a("a", "t", 1, false)]),
    );
    let b = to_libpetri(
        &cap,
        &Options {
            lenient: true,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(b.residue.approximations.len(), 1);
    assert_eq!(to_pflow(&b).unwrap(), cap);
}

#[test]
fn colours_are_unfolded_and_fold_back() {
    let doc = json!({
        "@context": "https://pflow.xyz/schema", "@type": "PetriNet",
        "token": ["https://pflow.xyz/tokens/red", "https://pflow.xyz/tokens/blue"],
        "places": {"a": {"initial": [2, 1], "x": 1, "y": 1}, "b": {"initial": [0, 0], "x": 2, "y": 1}},
        "transitions": {"t": {"role": "default", "x": 3, "y": 1}},
        "arcs": [
            {"source": "a", "target": "t", "weight": [1, 1], "inhibitTransition": false},
            {"source": "t", "target": "b", "weight": [1, 0], "inhibitTransition": false}
        ]
    });
    let b = to_libpetri(&doc, &Options::default()).unwrap();
    let names: Vec<&str> = b.net.places().iter().map(|p| p.name()).collect();
    assert!(
        names.contains(&"a@0") && names.contains(&"a@1") && names.contains(&"b@1"),
        "{names:?}"
    );
    assert_eq!(b.marking.get("a@0"), Some(&2));
    assert_eq!(to_pflow(&b).unwrap(), doc);
}

#[test]
fn libpetri_time_is_kept_in_the_residue_and_not_in_the_document() {
    use pflow_libpetri::TimingSpec;
    let doc = rich();
    let mut opts = Options::default();
    opts.timing.insert(
        "go".into(),
        TimingSpec::Window {
            earliest_ms: 100,
            latest_ms: 500,
        },
    );
    opts.timing
        .insert("fork".into(), TimingSpec::Deadline { by_ms: 50 });
    let b = to_libpetri(&doc, &opts).unwrap();
    let go = b
        .net
        .transitions()
        .iter()
        .find(|t| t.name() == "go")
        .unwrap();
    assert_eq!(go.timing().earliest(), 100);
    assert_eq!(go.timing().latest(), 500);
    // pflow's document is unchanged (no timed schema), the residue has it.
    assert_eq!(to_pflow(&b).unwrap(), doc);
    assert_eq!(b.residue.timing.len(), 2);
    // and it survives a trip through libpetri alone.
    let again = pflow_libpetri::from_libpetri(b.net.clone(), b.marking.clone()).unwrap();
    assert_eq!(again.residue.timing, b.residue.timing);
}

#[test]
fn capacity_is_a_complement_place_and_folds_back() {
    use pflow_libpetri::{encode_capacity, to_libpetri, to_pflow, Options};
    // slots/items conserve 3: items has capacity 3, enqueue +1 / dequeue -1.
    let doc = net(
        json!({"items": {"@type": "Place", "x": 1, "y": 1, "initial": [0], "capacity": [3]}, "slots": {"@type": "Place", "x": 2, "y": 1, "initial": [3], "capacity": [0]}}),
        json!({"enq": t(5), "deq": t(6)}),
        json!([
            a("slots", "enq", 1, false),
            a("enq", "items", 1, false),
            a("items", "deq", 1, false),
            a("deq", "slots", 1, false)
        ]),
    );
    let b = to_libpetri(
        &doc,
        &Options {
            defer_capacity: true,
            ..Default::default()
        },
    )
    .unwrap();
    let enc = encode_capacity(&b).unwrap();
    let names: Vec<&str> = enc.net.places().iter().map(|p| p.name()).collect();
    assert!(names.contains(&"items#cap"), "{names:?}");
    assert_eq!(enc.marking.get("items#cap"), Some(&3));
    assert_eq!(
        to_pflow(&enc).unwrap(),
        doc,
        "complement places are libpetri-side only"
    );
    // The encoding is exact here: pflow's reachable markings equal libpetri's, projected.
    let enq = enc
        .net
        .transitions()
        .iter()
        .find(|t| t.name() == "enq")
        .unwrap();
    assert!(enq
        .input_specs()
        .iter()
        .any(|i| i.place_name() == "items#cap"));
    let deq = enc
        .net
        .transitions()
        .iter()
        .find(|t| t.name() == "deq")
        .unwrap();
    assert!(deq.output_places().iter().any(|p| p.name() == "items#cap"));
}
