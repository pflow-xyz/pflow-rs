//! The shared firing vectors of the net JSON Schema: the `fires` sequences in
//! `pflow-core/tests/fixtures/net-schema/cases.json`, vendored from pflow-xyz
//! (`net-schema.lock`). Each is a list of transitions with every place's
//! tokens per color after it, or `null` where the transition is not enabled.
//! pflow-xyz replays them through `public/petri-sim.js` and go-pflow through
//! its two firing rules; here they go through [`pflow_metamodel`]'s.

use std::path::Path;

use serde_json::Value;

#[test]
fn the_shared_vectors_fire_as_they_do_in_js_and_go() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../pflow-core/tests/fixtures/net-schema/cases.json");
    let file: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    let mut fired = 0;
    for case in file["cases"].as_array().unwrap() {
        let Some(steps) = case.get("fires").and_then(Value::as_array) else {
            continue;
        };
        let name = case["name"].as_str().unwrap();
        let doc = serde_json::to_vec(&case["doc"]).unwrap();
        let (model, colors) = pflow_parser::model_from_json(&doc).unwrap();
        let mut marking = model.initial_marking();
        for (i, step) in steps.iter().enumerate() {
            fired += 1;
            let transition = step["transition"].as_str().unwrap();
            let want = step["marking"].as_object();
            assert_eq!(
                model.enabled(transition, &marking),
                want.is_some(),
                "{name}: step {i}: enabled"
            );
            let Some(want) = want else { continue };
            marking = model.fire(transition, &marking);
            let mut seen = 0;
            for (place, tokens) in want {
                let ids = match &colors {
                    Some(cm) => cm.expanded[place].clone(),
                    None => vec![place.clone()],
                };
                for (id, n) in ids.iter().zip(tokens.as_array().unwrap()) {
                    // A color copy no arc touches is dropped from the model.
                    let Some(got) = marking.get(id) else { continue };
                    seen += 1;
                    assert_eq!(Some(*got), n.as_i64(), "{name}: step {i}: {id}");
                }
            }
            assert_eq!(seen, marking.len(), "{name}: step {i}: places named");
        }
    }
    assert!(fired > 0, "no firing vectors");
}
