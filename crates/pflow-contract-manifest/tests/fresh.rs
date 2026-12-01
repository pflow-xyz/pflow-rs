//! The committed manifests are what the crate generates now, byte for byte.
//! After a change to a schema or a backend, rewrite them with
//! `make contract-manifests` and review the diff.

#[test]
fn manifests_are_fresh() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/manifests");
    let mut stale = Vec::new();
    for (name, body) in pflow_contract_manifest::all() {
        let path = format!("{dir}/{name}");
        let committed = std::fs::read_to_string(&path).unwrap_or_default();
        if committed != body {
            stale.push(name);
        }
    }
    assert!(
        stale.is_empty(),
        "stale manifests (run make contract-manifests): {stale:?}"
    );
}

#[test]
fn generation_is_deterministic() {
    assert_eq!(
        pflow_contract_manifest::all(),
        pflow_contract_manifest::all()
    );
}

#[test]
fn every_cel_vector_of_a_standard_passes() {
    let v: serde_json::Value = serde_json::from_str(&pflow_contract_manifest::all()[2].1).unwrap();
    let mut n = 0;
    for net in v["nets"].as_array().unwrap() {
        for x in net["vectors"].as_array().unwrap() {
            assert_eq!(x["result"], "pass", "{}", x["id"]);
            n += 1;
        }
    }
    assert!(n >= 40, "too few vectors: {n}");
}

#[test]
fn every_reference_names_an_element_of_the_dump() {
    let all = pflow_contract_manifest::all();
    let std: serde_json::Value = serde_json::from_str(&all[0].1).unwrap();
    let mut ids = std::collections::BTreeSet::new();
    for s in std["standards"].as_array().unwrap() {
        ids.insert(s["id"].as_str().unwrap().to_string());
        for e in s["elements"].as_array().unwrap() {
            ids.insert(e["id"].as_str().unwrap().to_string());
        }
    }
    for (name, body) in &all[1..] {
        let m: serde_json::Value = serde_json::from_str(body).unwrap();
        for net in m["nets"].as_array().unwrap() {
            for r in net["realizations"].as_array().unwrap() {
                assert!(
                    ids.contains(r["element"].as_str().unwrap()),
                    "{name}: {}",
                    r["element"]
                );
            }
            for r in net["extras"].as_array().unwrap() {
                assert!(
                    ids.contains(r["attached_to"].as_str().unwrap()),
                    "{name}: {}",
                    r["attached_to"]
                );
            }
        }
    }
}
