//! pflow-rewrite against go-pflow's rewrite goldens (`tests/fixtures/`, a
//! byte-for-byte copy of go-pflow `rewrite/testdata/`, pinned in
//! `go-pflow.lock`): the same rewritten net by CID, the same mapping, report
//! and check. A mismatch is a bug in the port, never fixed by regenerating.

use std::path::PathBuf;

use pflow_rewrite::{
    check_rewrite, net_from_document, read_to_loop, rewrite, rewrite_document, RewriteError,
    BISIMILAR, DIFFER,
};
use serde_json::Value;

const MAX_STATES: usize = 100_000;

fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

fn read(path: &str) -> Value {
    let raw = std::fs::read(fixtures().join(path)).unwrap_or_else(|e| panic!("{path}: {e}"));
    serde_json::from_slice(&raw).unwrap()
}

fn golden() -> Vec<Value> {
    read("golden.json")["nets"].as_array().unwrap().clone()
}

fn net(name: &str) -> Value {
    read(&format!("nets/{name}.json"))
}

#[test]
fn every_net_rewrites_as_go_pflow_does() {
    let nets = golden();
    assert_eq!(nets.len(), 6);
    for g in nets {
        let name = g["name"].as_str().unwrap();
        let doc = read(g["input"].as_str().unwrap());
        match rewrite_document(&doc, MAX_STATES) {
            Err(e) => {
                let RewriteError::Unbounded { ref place, .. } = e else {
                    panic!("{name}: {e}");
                };
                assert_eq!(
                    Some(place.as_str()),
                    g["unbounded_place"].as_str(),
                    "{name}"
                );
                assert_eq!(
                    e.to_string(),
                    g["error"].as_str().unwrap(),
                    "{name}: error text"
                );
            }
            Ok(res) => {
                assert!(
                    g["error"].is_null(),
                    "{name}: go-pflow refused it: {}",
                    g["error"]
                );
                assert_eq!(
                    res.original_cid,
                    g["input_cid"].as_str().unwrap(),
                    "{name}: input CID"
                );
                assert_eq!(
                    res.cid,
                    g["cid"].as_str().unwrap(),
                    "{name}: rewritten CID\n{}",
                    serde_json::to_string_pretty(&res.net).unwrap()
                );
                assert_eq!(
                    serde_json::to_value(&res.mapping).unwrap(),
                    g["mapping"],
                    "{name}: mapping"
                );
                assert_eq!(
                    serde_json::to_value(&res.report).unwrap(),
                    g["report"],
                    "{name}: report"
                );
                assert_eq!(
                    serde_json::to_value(&res.check).unwrap(),
                    g["check"],
                    "{name}: check"
                );
            }
        }
    }
}

#[test]
fn tic_tac_toe_has_7144_states_on_both_sides() {
    let res = rewrite_document(&net("tictactoe"), MAX_STATES).unwrap();
    let c = &res.check;
    eprintln!(
        "tic-tac-toe (Rust): original {} states / {} edges, rewritten {} states / {} edges, verdict {}",
        c.original_states, c.original_edges, c.rewritten_states, c.rewritten_edges, c.verdict
    );
    assert_eq!(c.verdict, BISIMILAR);
    assert_eq!((c.original_states, c.rewritten_states), (7144, 7144));
    assert_eq!(res.report.read_arcs.len(), 48);
}

#[test]
fn unbounded_is_refused_naming_the_place() {
    let n = net_from_document(&net("unbounded_inhibitor")).unwrap();
    match rewrite(&n) {
        Err(RewriteError::Unbounded { place, transitions }) => {
            assert_eq!(place, "q");
            assert_eq!(transitions, vec!["idle".to_string()]);
        }
        other => panic!("{other:?}"),
    }
    let (_, rep) = read_to_loop(&n).unwrap();
    assert!(!rep.changed, "ReadToLoop leaves inhibitors alone");
}

/// Un-netted mirror arcs (take post(p,t), give back pre(p,t)) would disable
/// requeue at urgent = 2; the check must catch it.
#[test]
fn unnetted_mirror_is_caught() {
    let orig = net_from_document(&net("priority_queue_capacity")).unwrap();
    let mut bad = rewrite(&orig).unwrap().net;
    bad.add_arc("urgent__bar", "requeue", vec![1.0], false);
    bad.add_arc("requeue", "urgent__bar", vec![1.0], false);
    let c = check_rewrite(&orig, &bad, MAX_STATES);
    assert_eq!(c.verdict, DIFFER);
    let cx = c.counterexample.unwrap();
    assert_eq!(cx.only_original, vec!["requeue".to_string()]);
    assert_eq!(cx.marking["urgent"], 2);
}

#[test]
fn dropped_read_is_caught() {
    let orig = net_from_document(&net("read_merge")).unwrap();
    let mut bad = orig.clone();
    bad.arcs
        .retain(|a| !(a.inhibit_transition && a.source == "take"));
    let c = check_rewrite(&orig, &bad, MAX_STATES);
    assert_eq!(c.verdict, DIFFER);
    assert!(c.counterexample.is_some());
}

#[test]
fn an_ordinary_net_is_unchanged() {
    let doc: Value = serde_json::from_str(
        r#"{"@context":"https://pflow.xyz/schema","@type":"PetriNet","@id":"zX",
            "places":{"a":{"initial":[1]},"b":{"initial":[0]}},"transitions":{"t":{}},
            "arcs":[{"source":"a","target":"t","weight":[1]},{"source":"t","target":"b","weight":[1]}]}"#,
    )
    .unwrap();
    let res = rewrite_document(&doc, 0).unwrap();
    assert!(!res.report.changed);
    assert_eq!(res.net, doc);
    assert_eq!(res.cid, res.original_cid);
    assert_eq!(res.check.verdict, BISIMILAR);
}
