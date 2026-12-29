//! The offline net tools, the hosted ones and the editor read a net the same
//! way: a lone weight of 0 is 1 in a one-colour net, and a guard is refused,
//! never fired past (pflow-xyz docs/net-schema.md, "Decided", 1 and 2).
//!
//! Ported from pflow-xyz `cmd/webserver/mcp_editor_agreement_test.go` (pull
//! request #168). The firing vectors are the shared ones, vendored under
//! `net-schema.lock` for pflow-core's reader; the nets below are that test's
//! own, since pflow-xyz keeps them in Go and not in a file.
#![cfg(feature = "learn")]

use pflow_hosted::{answer, call};
use serde_json::{json, Value};

const VECTORS: &str = include_str!("../../pflow-core/tests/fixtures/net-schema/cases.json");
const STATUS: &str = include_str!("../vendor/pflow-xyz/status.json");

fn ok(tool: &str, net: &Value, more: Value) -> Value {
    let mut args = more;
    args["net"] = net.clone();
    answer(tool, &args).unwrap_or_else(|e| panic!("{tool}: {e}"))
}

fn refused(tool: &str, net: &Value, more: Value) -> String {
    let mut args = more;
    args["net"] = net.clone();
    answer(tool, &args).expect_err(tool)
}

/// `weightZeroNet`: a lone 0 on an input, an output, a read arc and an
/// inhibitor. `go` moves one token from p to q while r holds one and b none.
fn weight_zero(blocked: i64, weight: i64) -> Value {
    let arc = |from: &str, to: &str, inhibit: bool| json!({"source": from, "target": to, "weight": [weight], "inhibitTransition": inhibit});
    json!({
        "@context": "https://pflow.xyz/schema", "@type": "PetriNet", "name": "weight 0 on every kind of arc",
        "places": {"p": {"initial": [2]}, "q": {"initial": [0]}, "r": {"initial": [1]}, "b": {"initial": [blocked]}},
        "transitions": {"go": {}},
        "arcs": [arc("p", "go", false), arc("go", "q", false), arc("go", "r", true), arc("b", "go", true)],
    })
}

/// `refusalGuardNet`, with the guard given.
fn guarded(guard: Value) -> Value {
    json!({
        "@context": "https://pflow.xyz/schema", "@type": "PetriNet",
        "places": {"p": {"initial": [1]}, "q": {"initial": [0]}}, "transitions": {"go": {"guard": guard}},
        "arcs": [{"source": "p", "target": "go"}, {"source": "go", "target": "q"}],
    })
}

/// `TestMCPFiresTheEditorsVectors`: `fire` gives the marking the vector gives,
/// colour by colour, and stops where the vector does.
#[test]
fn fire_plays_the_editors_vectors() {
    let vectors: Value = serde_json::from_str(VECTORS).unwrap();
    let mut played = 0;
    for case in vectors["cases"].as_array().unwrap() {
        let Some(fires) = case["fires"].as_array() else {
            continue;
        };
        played += 1;
        let (name, mut sequence) = (&case["name"], vec![]);
        for (i, step) in fires.iter().enumerate() {
            let transition = &step["transition"];
            let mut tried = sequence.clone();
            tried.push(transition.clone());
            let got = ok("fire", &case["doc"], json!({"sequence": tried}));
            assert_eq!(got["fired"], !step["marking"].is_null(), "{name} step {i}");
            let Some(want) = step["marking"].as_object() else {
                let enabled = got["enabled"].as_array().unwrap();
                assert!(!enabled.contains(transition), "{name} step {i}: {got}");
                continue;
            };
            sequence = tried;
            let marking = got["marking"].as_object().unwrap();
            for (place, counts) in want {
                let counts = counts.as_array().unwrap();
                for (colour, n) in counts.iter().enumerate() {
                    // an unfolded place is "p.<token>"; the vectors' tokens end red, then blue
                    let held = marking.iter().find(|(key, _)| match counts.len() {
                        1 => *key == place,
                        _ => {
                            key.starts_with(&format!("{place}."))
                                && key.ends_with(["red", "blue"][colour])
                        }
                    });
                    let held = held.unwrap_or_else(|| panic!("{name}: no {place} in {marking:?}"));
                    assert_eq!(held.1, n, "{name} step {i}: {place} colour {colour}");
                }
            }
        }
    }
    assert_eq!(played, 4, "the firing vectors");
}

/// `TestMCPToolsReadWeightZeroAsOne`, and `simulate`, `invariants` and the
/// read-back beside it.
#[test]
fn every_tool_reads_weight_zero_as_one() {
    let (open, shut) = (weight_zero(0, 0), weight_zero(1, 0));

    let r = ok("reachability", &open, json!({}));
    assert_eq!((&r["states"], &r["complete"]), (&json!(3), &json!(true)));
    let r = ok("reachability", &shut, json!({}));
    assert_eq!(
        (&r["states"], &r["dead_transitions"]),
        (&json!(1), &json!(["go"]))
    );
    assert_eq!(ok("info", &open, json!({}))["enabled"], json!(["go"]));
    assert_eq!(ok("info", &shut, json!({}))["enabled"], json!([]));
    assert_eq!(
        ok("incidence", &open, json!({}))["matrix"],
        json!([[0], [-1], [1], [0]])
    );
    let v = ok(
        "verify",
        &open,
        json!({"properties": [{"kind": "invariant", "expr": "p + q == 2"}]}),
    );
    assert_eq!(v["verdicts"][0]["status"], "proved");
    let v = ok("validate", &open, json!({}));
    assert_eq!(
        (&v["valid"], v["errors"].as_array().map_or(0, Vec::len)),
        (&json!(true), 0),
        "{v}"
    );

    // What is said of the net written with 0 is said of it written with 1,
    // the document itself apart.
    for blocked in [0, 1] {
        let (zero, one) = (weight_zero(blocked, 0), weight_zero(blocked, 1));
        for (tool, more, echo) in [
            ("reachability", json!({}), &[][..]),
            ("invariants", json!({}), &[]),
            ("incidence", json!({}), &[]),
            ("validate", json!({"reachability": true}), &[]),
            (
                "verify",
                json!({"properties": [{"kind": "deadlock-free"}, {"kind": "bounded"}, {"kind": "live"}]}),
                &[],
            ),
            ("fire", json!({"sequence": ["go", "go", "go"]}), &["net"]),
            ("info", json!({"scenario": ["go"]}), &["arcs"]),
            (
                "edit",
                json!({"ops": [{"op": "set_label", "id": "go", "label": "step"}]}),
                &["net", "cid"],
            ),
        ] {
            let said = |net: &Value| {
                let mut out = ok(tool, net, more.clone());
                for key in echo {
                    out.as_object_mut().unwrap().remove(*key);
                }
                out
            };
            assert_eq!(said(&zero), said(&one), "{tool}, b at {blocked}");
        }
    }

    // A continuous run moves by 1 too; a net with a gate is refused by name,
    // whatever weight its inhibitor is written with.
    let flow = |w: i64| {
        let mut net = weight_zero(0, w);
        net["arcs"].as_array_mut().unwrap().truncate(2);
        ok("simulate", &net, json!({"t_end": 1, "points": 3}))
    };
    assert_eq!(flow(0), flow(1));
    assert!(flow(0)["final"]["q"].as_f64().unwrap() > 1.0);
    assert!(refused("simulate", &open, json!({})).contains("stochastic"));
}

/// `simulate` runs each colour by itself, as go-pflow's ODE does: a 0 component
/// moves nothing, and a colour's own count drives its flow. The numbers are
/// pflow.xyz/mcp's (built from pflow-xyz `4cefa9c`) for this net.
#[test]
fn simulate_runs_each_colour_by_itself() {
    let net: Value = serde_json::from_str(include_str!("fixtures/nets/colored.jsonld")).unwrap();
    let r = ok("simulate", &net, json!({"t_end": 1, "points": 5}));
    for (place, want) in [
        ("Done", 6.495870807971122),
        ("Mix", 0.1741604623552313),
        ("Pool", 23.155808267318427),
    ] {
        let got = r["final"][place].as_f64().unwrap();
        assert!((got - want).abs() < 1e-9, "{place}: {got}, hosted {want}");
    }
}

/// `sde` and `what_if` read a lone 0 as 1 too, as the server does since it
/// stopped dropping the arc (pflow-xyz `executableDoc`, gone with pflow-native
/// f0d9eab): the answers are those of the net with the 1s written out.
#[test]
fn sde_and_what_if_read_a_lone_zero_as_one() {
    let same = |tool: &str, zero: &Value, one: &Value, more: Value| {
        let [mut z, mut o] = [zero, one].map(|net| ok(tool, net, more.clone()));
        for answer in [&mut z, &mut o] {
            // names the net asked about by its CID
            answer.as_object_mut().unwrap().remove("provenance");
        }
        assert_eq!(z, o, "{tool}");
        z
    };
    let [zero, one] = [0, 1].map(|w| {
        let mut net = weight_zero(0, w);
        net["arcs"].as_array_mut().unwrap().truncate(2);
        net
    });
    let args = json!({"runs": 2, "seed": 1, "t_end": 1});
    let r = same("sde", &zero, &one, args);
    assert!(r["final"]["q"].as_f64().unwrap() > 0.0, "{r}");
    let args = json!({"place": "p", "runs": 3, "t_end": 1000});
    let r = same("what_if", &zero, &one, args.clone());
    assert_eq!(r["finals"][0]["rows"][2][1], json!(2.0), "{r}");
    for blocked in [0, 1] {
        let [zero, one] = [0, 1].map(|w| weight_zero(blocked, w));
        same("what_if", &zero, &one, args.clone());
    }
}

/// `TestMCPGuardedNetIsRefusedNotFiredUnguarded`: by every tool that would fire
/// past the guard, by name and with the path that evaluates one.
#[test]
fn a_guarded_net_is_refused_not_fired_unguarded() {
    let net = guarded(json!("amount <= balance"));
    let status: Value = serde_json::from_str(STATUS).unwrap();
    let path = status["paths"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["id"] == "contracts")
        .unwrap()["text"]
        .as_str()
        .unwrap();
    let why = format!("transition \"go\" (amount <= balance): guards are not evaluated here, and the net would fire as if unguarded; remove the guard or model it with places and arcs. The hosted tools read plain nets (places, transitions, weighted arcs). A guard that only compares a count can be written as an arc weight; a model with guards or data is a token model. {path}");
    let refusal = format!("pflow-rs cannot read the net: {why}");

    for (tool, more) in [
        ("simulate", json!({})),
        ("reachability", json!({})),
        ("fire", json!({"sequence": ["go"]})),
        ("info", json!({})),
        ("info", json!({"read_back": true})),
        ("validate", json!({})),
        ("verify", json!({"properties": [{"kind": "bounded"}]})),
        ("invariants", json!({})),
        ("incidence", json!({})),
        ("sde", json!({})),
        ("what_if", json!({"place": "p"})),
    ] {
        assert_eq!(refused(tool, &net, more.clone()), refusal, "{tool}");
        let mut args = more;
        args["net"] = net.clone();
        assert_eq!(call(tool, &args), Err(refusal.clone()), "call {tool}");
    }

    // check answers, and says it there; edit gives the net back with a warning
    // and nothing read from it
    assert_eq!(
        ok("check", &net, json!({})),
        json!({"ok": false, "parse": why})
    );
    let e = ok(
        "edit",
        &net,
        json!({"ops": [{"op": "set_label", "id": "go", "label": "pay"}]}),
    );
    assert_eq!(
        e["warning"],
        format!("pflow-rs cannot read the result yet: {why}")
    );
    assert_eq!(e["net"]["transitions"]["go"]["guard"], "amount <= balance");
    assert!(e["cid"].is_string() && e["read_back"].is_null(), "{e}");

    // Tools that only name or draw the net still take it.
    let cid = ok("cid", &net, json!({}))["cid"].clone();
    let x = ok("export", &net, json!({}));
    assert!(cid.is_string() && x["cid"] == cid, "{cid} {x}");
    assert_eq!(x["net"]["transitions"], net["transitions"]);
    ok("export", &net, json!({"format": "svg"}));
}

#[test]
fn an_empty_guard_is_no_guard_and_every_guard_is_named() {
    for empty in [json!(""), json!("  "), Value::Null] {
        let r = ok("reachability", &guarded(empty.clone()), json!({}));
        assert_eq!(r["states"], 2, "{empty}");
        ok("check", &guarded(empty), json!({}));
    }
    let mut two = guarded(json!("n > 1"));
    two["transitions"]["again"] = json!({"guard": " m > 2 "});
    let e = refused("info", &two, json!({}));
    assert!(
        e.contains("transitions \"again\" (m > 2), \"go\" (n > 1): guards"),
        "{e}"
    );
    assert_eq!(
        refused("info", &guarded(json!(["n > 1"])), json!({})),
        "pflow-rs cannot read the net: transition \"go\": guard is not a string"
    );
}
