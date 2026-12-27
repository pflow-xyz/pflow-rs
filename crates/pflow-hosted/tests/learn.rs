//! The tutorial, the joined catalog, placement, `find` and the provenance
//! record, held to what pflow.xyz/mcp's handlers answer
//! (`fixtures/native/tutorial_goldens.json`, recorded by pflow-xyz's
//! `TestOfflineMirrorFiles`; `pflow-xyz-tutorial.lock`).
//!
//! Every answer and refusal must be equal, word for word, except:
//!   - which engine ran: `engine_version`, and `engine` in a simulate result;
//!   - the numbers of a continuous run, compared within 1e-9.
//!
//! A mismatch is a bug in the port or a deliberate change upstream; the file
//! is never edited here.
#![cfg(feature = "learn")]

use std::collections::BTreeMap;

use serde_json::{json, Value};

fn goldens() -> Value {
    serde_json::from_str(include_str!("fixtures/native/tutorial_goldens.json")).unwrap()
}

fn local(tool: &str) -> &str {
    tool.strip_prefix("pflow_").unwrap()
}

/// Every place two answers differ, by path.
fn diff(path: &str, got: &Value, want: &Value, out: &mut Vec<String>) {
    match (got, want) {
        (Value::Object(g), Value::Object(w)) => {
            for k in g.keys().chain(w.keys().filter(|k| !g.contains_key(*k))) {
                let at = format!("{path}.{k}");
                match (g.get(k), w.get(k)) {
                    (Some(g), Some(w)) => diff(&at, g, w, out),
                    (g, w) => out.push(format!("{at}: got {g:?}, want {w:?}")),
                }
            }
        }
        (Value::Array(g), Value::Array(w)) if g.len() == w.len() => {
            for (i, (g, w)) in g.iter().zip(w).enumerate() {
                diff(&format!("{path}[{i}]"), g, w, out);
            }
        }
        (Value::Number(g), Value::Number(w)) => {
            let (g, w) = (g.as_f64().unwrap(), w.as_f64().unwrap());
            let continuous = path.contains(".series.") || path.contains(".final.");
            if g != w && !(continuous && (g - w).abs() <= 1e-9 * w.abs().max(1.0)) {
                out.push(format!("{path}: got {g}, want {w}"));
            }
        }
        (g, w) if g == w => {}
        (Value::String(g), Value::String(w)) if path.ends_with(".engine_version") => {
            assert!(
                g.starts_with("pflow-rs ") && w.starts_with("go-pflow "),
                "{path}: {g} / {w}"
            );
        }
        (Value::String(g), Value::String(w)) if path.ends_with("result.engine") => {
            assert_eq!(g.replace("pflow-rs", "go-pflow"), *w, "{path}");
        }
        (g, w) => out.push(format!("{path}: got {g}, want {w}")),
    }
}

#[test]
fn every_recorded_answer_and_refusal_is_the_hosted_one() {
    let g = goldens();
    let cases = g["cases"].as_array().unwrap();
    assert!(cases.len() > 100, "{} cases", cases.len());
    let mut bad = vec![];
    for c in cases {
        let name = c["name"].as_str().unwrap();
        let got = pflow_hosted::call(local(c["tool"].as_str().unwrap()), &c["arguments"]);
        match (got, c.get("answer"), c.get("error")) {
            (Ok(got), Some(want), _) => diff(name, &got, want, &mut bad),
            (Err(got), _, Some(want)) if got == *want => {}
            (got, answer, error) => bad.push(format!(
                "{name}: got {}, want {}",
                got.map_or_else(
                    |e| format!("error {e:?}"),
                    |v| format!("answer {:.300}", v.to_string())
                ),
                error.map_or_else(
                    || format!("answer {:.300}", answer.unwrap().to_string()),
                    |e| format!("error {e}")
                ),
            )),
        }
    }
    assert!(
        bad.is_empty(),
        "{} differences:\n{}",
        bad.len(),
        bad[..bad.len().min(40)].join("\n")
    );
}

#[test]
fn every_syllabus_is_the_hosted_net() {
    let g = goldens();
    let syllabi = g["syllabi"].as_object().unwrap();
    assert_eq!(syllabi.len(), 6);
    for (path, cid) in syllabi {
        let menu = pflow_hosted::call("tour", &json!({"tutorial": {"path": path}})).unwrap();
        assert_eq!(menu["tutorial"]["syllabus"], *cid, "path {path}");
        assert_eq!(menu["tutorial"]["seal"], g["seal_version"]);
    }
}

/// All four answers, every combination of them.
#[test]
fn placement_is_the_hosted_sum() {
    let g = goldens();
    let table = pflow_hosted::learn::place::table().unwrap();
    let rows = g["placements"].as_array().unwrap();
    assert_eq!(rows.len(), 896);
    for r in rows {
        let given: BTreeMap<String, String> = serde_json::from_value(r["given"].clone()).unwrap();
        let p = table.place(&given).unwrap();
        let got = json!({
            "given": given, "persona": p.persona, "depth": p.depth, "toolchain": p.toolchain,
            "start": p.start, "reasons": p.reasons.len(),
        });
        for (k, v) in got.as_object().unwrap() {
            let want = r.get(k).cloned().unwrap_or(json!(""));
            assert_eq!(*v, want, "{k} of {}", r["given"]);
        }
    }
}

#[test]
fn find_is_the_hosted_search() {
    let g = goldens();
    let cat = pflow_hosted::learn::ontology::load().unwrap();
    for row in g["find"].as_array().unwrap() {
        let phrase = row["find"].as_str().unwrap();
        let got: Vec<Value> = cat
            .find(phrase)
            .iter()
            .map(|m| json!({"part": m.part.id, "label": m.label, "exact": m.exact, "words": m.words, "missing": m.missing}))
            .collect();
        assert_eq!(json!(got), row["matches"], "{phrase}");
    }
}

#[test]
fn the_provenance_of_a_call_is_the_hosted_record() {
    let g = goldens();
    for row in g["provenance"].as_array().unwrap() {
        let r = pflow_hosted::learn::provenance::record(
            row["tool"].as_str().unwrap(),
            &row["arguments"],
            "pflow-mcp test",
            &pflow_hosted::learn::provenance::seal,
        );
        assert_eq!(r["call"], row["call"], "{}", row["name"]);
        assert_eq!(r["engine"]["seal_version"], g["seal_version"]);
        assert!(
            serde_json::to_string(&r).unwrap().len() <= 2048,
            "{}",
            row["name"]
        );
    }
}

fn keys(v: &Value, out: &mut Vec<String>) {
    match v {
        Value::Object(m) => {
            for (k, v) in m {
                out.push(k.clone());
                keys(v, out);
            }
        }
        Value::Array(l) => l.iter().for_each(|v| keys(v, out)),
        _ => {}
    }
}

/// predict is the only op that returns a reveal: no other answer has the
/// engine's result, the right choice or the words written around it.
#[test]
fn only_predict_reveals() {
    let words: Value =
        serde_json::from_str(include_str!("../vendor/pflow-xyz/tutorial_lessons.json")).unwrap();
    let lessons = words["lessons"].as_array().unwrap();
    let mut seen = 0;
    for path in ["A", "B", "C", "D", "E", "F"] {
        let mut learned: Vec<String> = vec![];
        let on = |l: &&Value| l["paths"].as_array().unwrap().contains(&json!(path));
        for l in lessons.iter().filter(on) {
            let id = l["id"].as_str().unwrap();
            seen += 1;
            for shaky in [false, true] {
                if shaky && l["review"].is_null() {
                    continue;
                }
                let mut progress = json!({"learned": learned});
                if shaky {
                    progress["learned"].as_array_mut().unwrap().push(json!(id));
                    progress["shaky"] = json!([id]);
                }
                let q = if shaky { &l["review"] } else { &l["ask"] };
                for depth in ["outcome", "model", "math"] {
                    let out = pflow_hosted::call(
                        "tour",
                        &json!({"tutorial": {"op": "lesson", "path": path, "lesson": id, "depth": depth, "progress": progress}}),
                    )
                    .unwrap();
                    hides_the_answer(&out, q, &format!("{id} at {depth}"));
                }
            }
            learned.push(id.to_string());
        }
    }
    assert!(seen > 24, "{seen} lessons on the six paths");
}

fn hides_the_answer(out: &Value, q: &Value, name: &str) {
    let mut ks = vec![];
    keys(out, &mut ks);
    for k in [
        "engine", "answer", "outcome", "tour", "reveal", "expect", "value", "result",
    ] {
        assert!(!ks.iter().any(|x| x == k), "{name} has {k}");
    }
    let text = out.to_string();
    for d in ["outcome", "model", "math"] {
        // the reveal up to its first filled-in number
        let said = q["reveal"][d].as_str().unwrap().split('{').next().unwrap();
        assert!(said.len() < 12 || !text.contains(said), "{name}: {said}");
    }
}

/// There is no page to deliver to here: refused, naming the next step.
#[test]
fn page_delivery_is_refused_with_the_next_step() {
    for op in ["lesson", "predict"] {
        let e = pflow_hosted::call(
            "tour",
            &json!({"tutorial": {"op": op, "lesson": "tokens", "prediction": "b", "deliver": "page"}}),
        )
        .unwrap_err();
        assert!(
            e.starts_with("tutorial.deliver: ")
                && e.contains("Leave deliver out")
                && e.contains("https://pflow.xyz/mcp"),
            "{e}"
        );
    }
}

/// Every engine block re-runs: the same tool and arguments, called by name,
/// give the result the reveal quoted, with only the words added around it.
/// `ssa` and `lean` are not tools here, so those two run inside a lesson only.
#[test]
fn an_engine_block_re_runs() {
    let mut again = 0;
    for c in goldens()["cases"].as_array().unwrap() {
        if c["tool"] != "pflow_tour" || c["answer"].get("engine").is_none() {
            continue;
        }
        let e = &pflow_hosted::call("tour", &c["arguments"]).unwrap()["engine"];
        let mut blocks = vec![e];
        blocks.extend(
            ["compared_with", "replayed_with"]
                .iter()
                .filter_map(|k| e.get(k)),
        );
        for b in blocks {
            let tool = local(b["tool"].as_str().unwrap());
            if !pflow_hosted::TOOLS.contains(&tool) {
                assert!(matches!(tool, "ssa" | "lean"), "{tool}");
                continue;
            }
            let mut out = pflow_hosted::answer(tool, &b["args"]).unwrap();
            let fields = out.as_object_mut().unwrap();
            fields.retain(|k, _| k != "in_plain_words" && k != "glossary");
            assert_eq!(out, b["result"], "{}", c["name"]);
            again += 1;
        }
    }
    assert!(again > 80, "{again}");
}
