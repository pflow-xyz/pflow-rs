//! `design_cid`: blind to layout and listing order, not to names.

mod common;

use std::collections::BTreeMap;
use std::path::Path;

use common::{Rng, Spec};
use pflow_canon::{canonicalize, design};
use serde_json::{json, Map, Value};

fn dcid(d: &Value) -> String {
    design(d).unwrap_or_else(|e| panic!("{e}: {d}")).design_cid
}
fn scid(d: &Value) -> String {
    canonicalize(d).unwrap().shape_cid
}

/// Ids in the order [available, reserved, sold, reserve, release, sell].
fn tickets(n: [&str; 6]) -> Value {
    let [available, reserved, sold, reserve, release, sell] = n;
    let arc = |s: &str, t: &str| json!({"@type": "Arrow", "source": s, "target": t, "weight": [1], "inhibitTransition": false});
    json!({
        "@context": "https://pflow.xyz/schema", "@type": "PetriNet", "@version": "1.1",
        "token": ["https://pflow.xyz/tokens/black"],
        "places": {
            available: {"@type": "Place", "initial": [3], "capacity": [0], "offset": 0, "x": 100, "y": 100},
            reserved: {"@type": "Place", "initial": [0], "capacity": [0], "offset": 0, "x": 300, "y": 100},
            sold: {"@type": "Place", "initial": [0], "capacity": [0], "offset": 0, "x": 500, "y": 100},
        },
        "transitions": {
            reserve: {"@type": "Transition", "x": 200, "y": 60},
            release: {"@type": "Transition", "x": 200, "y": 160},
            sell: {"@type": "Transition", "x": 400, "y": 100},
        },
        "arcs": [arc(available, reserve), arc(reserve, reserved), arc(reserved, release),
                 arc(release, available), arc(reserved, sell), arc(sell, sold)],
    })
}
const NAMES: [&str; 6] = [
    "available",
    "reserved",
    "sold",
    "reserve",
    "release",
    "sell",
];

#[test]
fn the_canonical_text_is_pinned() {
    let d = design(&tickets(NAMES)).unwrap();
    assert_eq!(
        d.design,
        concat!(
            r#"{"arcs":[["available","reserve",0,[1]],["release","available",0,[1]],["reserve","reserved",0,[1]],"#,
            r#"["reserved","release",0,[1]],["reserved","sell",0,[1]],["sell","sold",0,[1]]],"#,
            r#""places":{"available":{"capacity":[],"initial":[3],"label":null},"reserved":{"capacity":[],"initial":[],"label":null},"#,
            r#""sold":{"capacity":[],"initial":[],"label":null}},"token":["https://pflow.xyz/tokens/black"],"#,
            r#""transitions":{"release":{"guard":null,"label":null,"rate":1,"role":"default"},"#,
            r#""reserve":{"guard":null,"label":null,"rate":1,"role":"default"},"sell":{"guard":null,"label":null,"rate":1,"role":"default"}},"v":1}"#
        )
    );
}

#[test]
fn swapped_names_are_another_design_of_the_same_shape() {
    let a = tickets(NAMES);
    let b = tickets([
        "available",
        "reserved",
        "sold",
        "reserve",
        "sell",
        "release",
    ]);
    assert_eq!(scid(&a), scid(&b));
    assert_ne!(dcid(&a), dcid(&b));
}

#[test]
fn what_does_not_change_the_design() {
    let base = tickets(NAMES);
    let want = dcid(&base);
    let same = |what: &str, f: &dyn Fn(&mut Value)| {
        let mut d = base.clone();
        f(&mut d);
        assert_ne!(d, base, "{what}: no change made");
        assert_eq!(dcid(&d), want, "{what}");
    };
    same("arcs reversed", &|d| {
        d["arcs"].as_array_mut().unwrap().reverse()
    });
    same("box moved", &|d| d["places"]["sold"]["x"] = json!(510));
    same("offset", &|d| d["places"]["sold"]["offset"] = json!(2));
    same("title", &|d| d["name"] = json!("Tickets"));
    same("description", &|d| d["description"] = json!("three seats"));
    same("parents", &|d| {
        d["parents"] = json!(["z4EBG9j3Sc6eYFgCV1MWevVjLw6nxF6BJuvrjjEBR7KTrYiURcw"])
    });
    same("default token left out", &|d| {
        drop(d.as_object_mut().unwrap().remove("token"))
    });
    same("default weight left out", &|d| {
        drop(d["arcs"][0].as_object_mut().unwrap().remove("weight"))
    });
    same("unbounded as null", &|d| {
        d["places"]["sold"]["capacity"] = json!([null])
    });
    same("default rate written", &|d| {
        d["transitions"]["sell"]["rate"] = json!(1)
    });
    same("default role written", &|d| {
        d["transitions"]["sell"]["role"] = json!("default")
    });
    same("label repeats the id", &|d| {
        d["transitions"]["sell"]["label"] = json!("sell")
    });
    same("empty guard", &|d| {
        d["transitions"]["sell"]["guard"] = json!(" ")
    });
}

#[test]
fn what_changes_the_design() {
    let base = tickets(NAMES);
    let mut seen = BTreeMap::from([(dcid(&base), "base".to_string())]);
    let mut differs = |what: &str, f: &dyn Fn(&mut Value)| {
        let mut d = base.clone();
        f(&mut d);
        if let Some(other) = seen.insert(dcid(&d), what.to_string()) {
            panic!("{what} has the design_cid of {other}");
        }
    };
    differs("weight", &|d| d["arcs"][3]["weight"] = json!([2]));
    differs("marking", &|d| {
        d["places"]["available"]["initial"] = json!([4])
    });
    differs("capacity", &|d| {
        d["places"]["sold"]["capacity"] = json!([3])
    });
    differs("inhibitor", &|d| {
        d["arcs"][0]["inhibitTransition"] = json!(true)
    });
    differs("rate", &|d| d["transitions"]["sell"]["rate"] = json!(2));
    differs("zero rate", &|d| {
        d["transitions"]["sell"]["rate"] = json!(0)
    });
    differs("role", &|d| {
        d["transitions"]["sell"]["role"] = json!("clerk")
    });
    differs("guard", &|d| {
        d["transitions"]["sell"]["guard"] = json!("sold < 3")
    });
    differs("place label", &|d| {
        d["places"]["sold"]["label"] = json!("Sold")
    });
    differs("transition label", &|d| {
        d["transitions"]["sell"]["label"] = json!("Sell")
    });
    differs("colour", &|d| {
        d["token"] = json!(["https://pflow.xyz/tokens/red"])
    });
    differs("no colour", &|d| d["token"] = json!([]));
    differs("arc removed", &|d| {
        drop(d["arcs"].as_array_mut().unwrap().pop())
    });
    differs("arc doubled", &|d| {
        let a = d["arcs"][0].clone();
        d["arcs"].as_array_mut().unwrap().push(a)
    });
    differs("arc turned", &|d| {
        d["arcs"][0]["source"] = json!("reserve");
        d["arcs"][0]["target"] = json!("available")
    });
    differs("place added", &|d| d["places"]["refunded"] = json!({}));
}

/// Two colours, listed in either order, every vector written to match.
fn two_colours(flip: bool) -> Value {
    let v = |red: u32, blue: u32| {
        if flip {
            json!([blue, red])
        } else {
            json!([red, blue])
        }
    };
    json!({
        "token": if flip { json!(["blue", "red"]) } else { json!(["red", "blue"]) },
        "places": {"p": {"initial": v(2, 5), "capacity": v(0, 9)}},
        "transitions": {"t": {}},
        "arcs": [{"source": "p", "target": "t", "weight": v(1, 0)},
                 {"source": "p", "target": "t", "weight": v(0, 3)}],
    })
}

#[test]
fn the_order_colours_are_listed_in_is_not_the_design() {
    let (a, b) = (two_colours(false), two_colours(true));
    assert_eq!(design(&a).unwrap(), design(&b).unwrap());
    // Relisting the names without moving the numbers is another net.
    let mut c = a.clone();
    c["token"] = b["token"].clone();
    assert_ne!(dcid(&a), dcid(&c));
}

#[test]
fn malformed_names_and_numbers_are_refused() {
    for (at, v) in [
        ("/transitions/sell/rate", json!("fast")),
        ("/transitions/sell/label", json!({"en": "Sell"})),
        ("/places/sold/label", json!(7)),
        ("/token", json!("black")),
        ("/token", json!([1])),
    ] {
        let mut d = tickets(NAMES);
        for (k, n) in [("rate", json!(1)), ("label", json!("x"))] {
            d["transitions"]["sell"][k] = n.clone();
            d["places"]["sold"][k] = n;
        }
        *d.pointer_mut(at).unwrap() = v.clone();
        assert!(design(&d).is_err(), "{at} = {v}");
    }
    let e = design(&json!({"@type": "PetriNetBundle"})).unwrap_err();
    assert!(e.0.contains("design_cid") && !e.0.contains("shape"), "{e}");
}

/// The same net written another way: arcs and keys re-listed, boxes moved,
/// vectors padded.
fn rewritten(d: &Value, rng: &mut Rng) -> Value {
    let mut out = d.clone();
    for s in ["places", "transitions"] {
        let mut items: Vec<(String, Value)> = d[s]
            .as_object()
            .unwrap()
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        rng.shuffle(&mut items);
        for (_, v) in items.iter_mut() {
            v["x"] = json!(rng.below(900));
            v["y"] = json!(rng.below(900));
            for k in ["initial", "capacity"] {
                if let Some(Value::Array(a)) = v.get_mut(k) {
                    for _ in 0..rng.below(3) {
                        a.push(json!(0));
                    }
                }
            }
        }
        out[s] = Value::Object(items.into_iter().collect::<Map<_, _>>());
    }
    rng.shuffle(out["arcs"].as_array_mut().unwrap());
    out
}

#[test]
fn random_nets_rewritten_keep_it_and_renamed_lose_it() {
    let mut rng = Rng(20270102);
    for _ in 0..400 {
        let (np, nt, density, colors) = (
            1 + rng.below(8),
            1 + rng.below(8),
            10 + rng.below(50),
            1 + rng.below(3),
        );
        let spec = Spec::random(&mut rng, np, nt, density, colors, true);
        let d = spec.doc(&mut rng);
        for _ in 0..3 {
            let r = rewritten(&d, &mut rng);
            assert_eq!(dcid(&d), dcid(&r));
            // Equal designs have equal shapes.
            assert_eq!(scid(&d), scid(&r));
        }
        let renamed = spec.doc(&mut rng);
        assert_eq!(scid(&d), scid(&renamed));
        assert_ne!(dcid(&d), dcid(&renamed));
    }
}

fn corpus() -> Vec<(String, String)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let mut out = Vec::new();
    for dir in ["corpus", "edge"] {
        for e in std::fs::read_dir(root.join(dir)).unwrap() {
            let p = e.unwrap().path();
            let name = format!("{dir}/{}", p.file_name().unwrap().to_string_lossy());
            out.push((name, std::fs::read_to_string(&p).unwrap()));
        }
    }
    out.sort();
    out
}

/// The canonical design as a Shape A document.
fn net_of_design(d: &str) -> Value {
    let mut v: Value = serde_json::from_str(d).unwrap();
    let arcs: Vec<Value> = v["arcs"].as_array().unwrap().iter()
        .map(|a| json!({"source": a[0], "target": a[1], "inhibitTransition": a[2] == json!(1), "weight": a[3]}))
        .collect();
    v["arcs"] = json!(arcs);
    v.as_object_mut().unwrap().remove("v");
    v
}

#[test]
fn the_canonical_design_reads_back_as_the_same_net() {
    // Nothing in the definition is lost on the way in: the text alone
    // rebuilds a net with the same design and the same shape.
    let (mut n, mut shapes) = (0, 0);
    for (name, text) in corpus() {
        let doc: Value = serde_json::from_str(&text).unwrap();
        let Ok(d) = design(&doc) else { continue };
        let back = net_of_design(&d.design);
        assert_eq!(design(&back).unwrap(), d, "{name}");
        // shape_cid reads colours by position, so it can only be compared when
        // sorting the colours moved nothing.
        if doc
            .get("token")
            .is_none_or(|t| t.is_null() || *t == back["token"])
        {
            assert_eq!(scid(&back), scid(&doc), "{name}");
            shapes += 1;
        }
        n += 1;
    }
    assert!(n >= 40 && shapes >= 30, "{n} nets, {shapes} shapes");
}

/// Pinned like `goldens.json`: a mismatch is a bug, never a reason to
/// re-record. `PFLOW_CANON_BLESS=1` is for a new `DESIGN_VERSION`.
#[test]
fn corpus_matches_design_goldens() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/design-goldens.json");
    let got: BTreeMap<String, Value> = corpus()
        .into_iter()
        .map(|(name, text)| {
            let v = match pflow_canon::design_json(&text) {
                Ok(d) => json!({"design_cid": d.design_cid}),
                Err(e) => json!({"error": e.0}),
            };
            (name, v)
        })
        .collect();
    if std::env::var("PFLOW_CANON_BLESS").is_ok() {
        let doc = json!({
            "about": "design_cid of every net in the pflow-canon corpus; generated by `PFLOW_CANON_BLESS=1 cargo test -p pflow-canon --test design`",
            "design_version": pflow_canon::DESIGN_VERSION,
            "nets": got,
        });
        std::fs::write(&path, serde_json::to_string_pretty(&doc).unwrap() + "\n").unwrap();
        return;
    }
    let want: Value =
        serde_json::from_str(&std::fs::read_to_string(&path).expect("design-goldens.json"))
            .unwrap();
    assert_eq!(json!(got), want["nets"]);
}
